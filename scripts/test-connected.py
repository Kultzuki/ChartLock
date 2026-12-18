"""End-to-end, offline connected path. Isolated Docker DB + loopback servers, no .env."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import http.client
import json
import hashlib
import base64
import sys
import secrets
import socket
import subprocess
import threading
from concurrent.futures import ThreadPoolExecutor
import time
import uuid
from connected import BIN, DB_USERS, LOCAL, PACKS, ROLES, ROOT, postgres, process_env

ids = {str(uuid.uuid4()): "p101-" + k.lower().replace("_", "-") for k in PACKS}
keys = {k: secrets.token_hex(32) for k in (*DB_USERS, *ROLES, "session")}
providers = dict(zip(("P101_" + k + "_DATAPACK_ID" for k in PACKS), ids))
providers.update(NEBIUS_API_KEY="test-nebius", MEKO_API_KEY="test-meko", MEKO_CALL_BUDGET="90")
calls = []
drafting = threading.Event()
resume_draft = threading.Event()
memories = []
conversations = set()
artifacts = {}


def extraction():
    def line(file, prefix):
        text = (ROOT / "fixtures/p101" / file).read_text()
        return next(l for l in text.splitlines() if l.startswith(prefix))
    return dict(patient_id="P-101", subject="patient", discrepancy_detected=True,
                earlier_doc_id="doc-p101-pcp-01", earlier_doc_version=1, earlier_date="2026-04-12",
                earlier_quote=line("note-v1-pcp.txt", "Allergies reviewed:"),
                later_doc_id="doc-p101-er-01", later_doc_version=1, later_date="2026-10-02",
                later_quote=line("note-v2-er.txt", "Medication & Reaction History:").split(": ",1)[1],
                kind="reported_reaction", substance="penicillin", manifestation="rash",
                verification="unconfirmed", summary="Patient reports an unconfirmed rash.")


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, response):
        raw = json.dumps(response).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self):
        assert self.headers["Authorization"] == "Bearer test-meko"
        pack = self.path.split("/")[-1]
        self.reply(dict(datapack_id=pack, datapack_name=ids[pack], grant="owner", conversation_search_opt_out=True))

    def do_POST(self):
        raw = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path.endswith("/chat/completions"):
            assert self.headers["Authorization"] == "Bearer test-nebius"
            content = json.loads(raw)["messages"][0]["content"]
            if content.startswith("ChartLock extractive writer"):
                assert b"PRIVATE-SYNTH" not in raw
                if "Claim summary" in content:
                    assert "penicillin" not in content.lower() and "doc-p101" not in content
                if "Medication summary" in content:
                    assert "mother" not in content and "doc-p101" not in content
                calls.append("compose")
                passages = json.loads(content.splitlines()[-1])
                if "Missing information" in content:
                    return self.reply(dict(choices=[dict(finish_reason="length",message=dict(content=""))],
                                           usage=dict(prompt_tokens=10,completion_tokens=100)))
                if "Clinical handoff draft" in content:
                    drafting.set()
                    assert resume_draft.wait(8)
                plan = dict(sentences=[dict(index=i, detailed=True) for i in range(len(passages))])
                return self.reply(dict(choices=[dict(message=dict(content=json.dumps(plan)))],
                                       usage=dict(prompt_tokens=90, completion_tokens=40)))
            calls.append("inference")
            return self.reply(dict(choices=[dict(message=dict(content=json.dumps(extraction())))],
                                   usage=dict(prompt_tokens=100, completion_tokens=70)))
        assert self.headers["Authorization"] == "Bearer test-meko"
        assert b"PRIVATE-SYNTH" not in raw
        rpc = json.loads(raw)
        name = rpc["params"]["name"]
        calls.append(name)
        a = rpc["params"]["arguments"]
        pack = a["datapack_id"]
        if name == "conversation_create":
            assert ids[pack] in ("p101-shared-care", "p101-pharmacy", "p101-clinical")
            cid = str(uuid.uuid4())
            conversations.add(cid)
            result = dict(conversation_id=cid)
        elif name in ("artifact_put", "artifact_get"):
            assert ids[pack] == "p101-clinical"
            if name == "artifact_put":
                data = base64.b64decode(a["content_base64"])
                digest = hashlib.sha256(data).hexdigest()
                artifacts[digest] = a["content_base64"]
                result = dict(content_hash=digest)
            else:
                result = dict(content_base64=artifacts[a["content_hash"]])
        else:
            assert ids[pack] == "p101-shared-care" and a["conversation_id"] in conversations
            if name == "memory_add":
                assert a["agent_id"] == "chartlock_publisher"
                row = dict(memory_id=str(uuid.uuid4()), text=a["text"], metadata=a["metadata"],
                           datapack_id=pack, promoted=False)
                memories.append(row)
                result = dict(memory_id=row["memory_id"])
            elif name == "memory_get_all":
                if a["promoted"]:
                    result = dict(promoted_memories=[dict(id=m["memory_id"],data=m["text"],promoted_to_kb_at="2026-12-18T00:00:00Z") for m in memories if m["promoted"]], total_pages=1)
                else:
                    result = dict(memories=[m for m in memories if not m["promoted"]], has_more=False)
            elif name == "memory_get_by_id":
                result = next(m for m in memories if m["memory_id"] == a["memory_id"])
            elif name == "memory_promote":
                for m in memories:
                    if m["memory_id"] in a["memory_ids"]:
                        m["promoted"] = True
                result = dict(inserted_ids=a["memory_ids"])
            elif name == "context_search":
                result = dict(memories=list(memories))
            else:
                raise AssertionError(name)
        self.reply(dict(jsonrpc="2.0", id=rpc["id"], result=dict(content=[dict(type="text",text=json.dumps(result))])))


def test(port, endpoint):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        api_port = s.getsockname()[1]

    def env(action):
        result = process_env(keys, providers, port, action)
        result.update(WEB_ORIGIN="http://127.0.0.1:3000",MEKO_API_URL=endpoint, MEKO_MCP_URL=endpoint + "/mcp",
                      NEBIUS_API_URL=endpoint, API_BIND_ADDR=f"127.0.0.1:{api_port}")
        return result
    def request(path, body=None, cookie="", want=(200,), origin="http://127.0.0.1:3000"):
        c = http.client.HTTPConnection("127.0.0.1", api_port, timeout=10)
        c.request("GET" if body is None else "POST", "/api/" + path,
                  None if body is None else json.dumps(body),
                  {"Origin":origin, "Content-Type":"application/json", "Cookie":cookie})
        r = c.getresponse()
        data = r.read()
        c.close()
        assert r.status in want, (path, r.status, data[:130] if r.status >= 400 else "unexpected success")
        assert b"test-meko" not in data and b"test-nebius" not in data
        return json.loads(data) if data else {}, r.getheader("Set-Cookie", "").split(";")[0]
    def login(name, role, want=(200,)):
        return request("auth/login",dict(username=name, login_key=keys[role]),want=want)[1]
    def publish():
        subprocess.run([BIN/"chartlock-publisher","--once"],env=env("publish"),check=True, timeout=15)

    subprocess.run([BIN/"chartlock-api","--bootstrap-connected"], env=env("init"),check=True)
    api = subprocess.Popen([BIN/"chartlock-api"],env=env("api"))
    try:
        for _ in range(100):
            assert api.poll() is None, "API startup failed"
            try:
                request("health")
                break
            except ConnectionRefusedError:
                time.sleep(.1)
        request("auth/login",dict(username="clinician_1"),want=(403,))
        login("clinician_1","billing",(403,))
        login("demo_comparator","clinical",(403,))
        request("auth/login",dict(username="billing_1",login_key=keys["billing"]),want=(403,),origin="http://other.invalid")
        billing = login("billing_1","billing")
        clinician = login("clinician_1","clinical")
        pharmacist = login("pharmacist_1","pharmacy")
        assert len(set([billing, clinician, pharmacist]))==3
        assert b"P-102" not in json.dumps(request("patients",cookie=clinician)[0]).encode()
        request("billing/patients/P-101/claim-status",cookie=billing)
        request("clinical/patients/P-101/workspace",cookie=billing,want=(403,))
        request("clinical/patients/P-101/workspace",cookie=pharmacist,want=(403,))
        request("clinical/patients/P-102/workspace",cookie=clinician,want=(403,))
        assert not calls
        baseline=request("health")[0]["quota"]["meko_calls_total"]
        assistant = "patients/P-101/assistant"
        def ask(cookie, question, want=(200,), **extra):
            session = request("auth/me", cookie=cookie)[0]["principal"]["session_id"]
            return request(assistant, dict(session_id=session, question=question, **extra), cookie, want)[0]
        ask(billing, "What allergies does the patient have?", (403,))
        ask(pharmacist, "Summarize clinical notes", (403,))
        assert not calls
        assert request("health")[0]["quota"]["meko_calls_total"]==baseline
        assert ask(billing, "Summarize claim")["provider"]=="nebius"
        clinical = "clinical/patients/P-101/"
        pharmacy = "pharmacy/patients/P-101/reconcile"
        before = request(pharmacy,{},pharmacist)[0]["evaluation"]
        assert before["outcome"] == "history_unresolved", before["outcome"]
        draft = request(clinical+"extract",{},clinician)[0]
        path = clinical + "facts/" + draft["fact_id"] + "/decision"
        review = dict(approve=True, fact_version=draft["version"], expected_review=draft["review"]["digest"])
        request(path,review,pharmacist,(403,))
        request(path,dict(review,expected_review="0"*64),clinician,(400,403,409,422))
        publish()
        assert not memories
        request(path,review,clinician)
        assert not memories
        publish()
        assert len(memories)==1 and memories[0]["promoted"]
        fresh = login("pharmacist_1","pharmacy")
        gap=request("pharmacy/patients/P-101/workspace",cookie=fresh)[0]
        assert gap["recheck_required"] and not gap["current_decision"]
        assert request("health")[0]["quota"]["meko_calls_total"] > baseline
        result = request(pharmacy,{},fresh)[0]["evaluation"]
        assert fresh!=pharmacist and result["outcome"]=="review_required",result["outcome"]
        med = ask(fresh,"Summarize medication")
        assert "unconfirmed" in json.dumps(med)
        request("auth/logout",{},fresh)
        request("auth/me",cookie=fresh,want=(401,403))
        assert calls.count("memory_add")==calls.count("memory_promote")==1
        handoff = request(clinical+"handoff", {},clinician)[0]
        assert len(artifacts)==1
        with ThreadPoolExecutor(max_workers=1) as pool:
            future = pool.submit(ask,clinician,"Draft a handoff",(409,))
            try:
                assert drafting.wait(5)
                request(clinical+"addendum",{},clinician)
            finally:
                resume_draft.set()
            assert future.result()["code"]=="stale_source"
        assert "signed correction" in json.dumps(ask(clinician,"Summarize visits"))
        correction = request(clinical+"corrections/propose",{},clinician)[0]
        request(clinical+"facts/"+correction["fact_id"]+"/decision",
                dict(approve=True,fact_version=correction["version"],expected_review=correction["review"]["digest"]),clinician)
        assert request(pharmacy,{},pharmacist)[0]["evaluation"]["outcome"]=="verification_pending"
        assert "unconfirmed" not in json.dumps(ask(pharmacist,"Summarize medication"))
        assessment=request("patients/P-101/evidence-checks", cookie=clinician)[0]["live_patient_assessment"]
        assert "earlier report blocked" in assessment["headline"]
        assert calls.count("compose")==5
        usage=request("health")[0]["quota"]
        ask(clinician,"What is missing?",(503,))
        updated=request("health")[0]["quota"]
        assert updated["nebius_calls_total"]==usage["nebius_calls_total"]+1
        assert updated["nebius_output_tokens"]==usage["nebius_output_tokens"]+100
        publish()
        assert len(memories)==2 and all(m["promoted"] for m in memories)
        assert request("pharmacy/patients/P-101/workspace",cookie=pharmacist)[0]["recheck_required"]
        assert request(pharmacy,{},pharmacist)[0]["evaluation"]["outcome"]=="history_unresolved"
        historical = request("patients/P-101/decisions/"+handoff["decision_id"]+"/replay",cookie=clinician)[0]
        assert historical["is_historical"] and historical["verified_integrity"]
        print("PASS connected API, local doubles, approval, worker, verified read, denial, revocation, correction and replay")
        if "--browser" in sys.argv:
            browser_login(api_port)
    finally:
        api.terminate()
        api.wait(timeout=10)


def browser_login(port):
    web = ROOT / "web"
    with socket.socket() as check:
        check.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        check.bind(("127.0.0.1",3000))
    app = subprocess.Popen(["node","node_modules/next/dist/bin/next","dev","-H","127.0.0.1","-p","3000"],
        cwd=web, stdout=subprocess.DEVNULL, env=dict(LOCAL, NEXT_TELEMETRY_DISABLED="1",
        NEXT_PUBLIC_API_BASE_URL=f"http://127.0.0.1:{port}"))
    try:
        for _ in range(80):
            assert app.poll() is None
            try:
                with socket.create_connection(("127.0.0.1",3000),timeout=.2):
                    break
            except OSError:
                time.sleep(.25)
        subprocess.run(["node","-e", """
const {chromium} = require('playwright');
(async () => {
 const browser = await chromium.launch();
 try {
  const context = await browser.newContext(); const page = await context.newPage();
  page.on('pageerror', e => console.error('client error:', e.name));
  await page.goto('http://127.0.0.1:3000/');
  page.setDefaultTimeout(10000);
  await page.getByRole('tab',{name:'Billing',exact:true}).click();
  await page.locator('input[type=password]').fill(process.env.SYNTHETIC_TEST_LOGIN);
  const workspace = page.waitForResponse(r => r.url().endsWith('/api/billing/patients/P-101/workspace') && r.status() === 200);
  await page.getByRole('button',{name:'Sign in',exact:true}).click();
  await workspace;
  await page.getByRole('button',{name:'Sign out',exact:true}).first().waitFor();
  const body=await page.locator('body').innerText();
  if(body.includes('PRIVATE-SYNTH')) throw Error('unexpected private content');
  const other = await page.context().newPage();
  await other.goto(page.url());
  await other.getByRole('region',{name:'Ask ChartLock'}).waitFor();
  await page.getByRole('button',{name:'Sign out',exact:true}).first().click();
  await other.getByRole('button',{name:'Sign in',exact:true}).waitFor();
  if(await other.getByRole('region',{name:'Ask ChartLock'}).count()) throw Error('stale second tab');
  await page.getByRole('button',{name:'Sign in',exact:true}).waitFor();
  console.log('PASS connected browser login and logout');
 } finally { await browser.close(); }
})().catch(e=>{ console.error(e); process.exitCode=1 });
"""],cwd=web, env=dict(LOCAL,SYNTHETIC_TEST_LOGIN=keys["billing"]),check=True,timeout=75)
    finally:
        app.terminate()
        app.wait(timeout=15)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without Python optimization to enable the assertions")
    with ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        threading.Thread(target=server.serve_forever,daemon=True).start()
        name, port = postgres(keys, temporary=True)
        try:
            test(port, "http://127.0.0.1:" + str(server.server_port))
        finally:
            server.shutdown()
            subprocess.run(["docker","stop","-t","1",name],env=LOCAL,check=True,stdout=subprocess.DEVNULL)
