"""Local, single-account connected demo. No cloud access in init, web or check."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import secrets
import subprocess
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
STATE = ROOT / ".local-state/connected"
BIN = ROOT / "target/debug"
PG = "chartlock-connected-pg"
ROLES = ("clinical", "pharmacy", "billing")
DB_USERS = ("chartlock_admin", "chartlock_app", "chartlock_publisher")
PACKS = ("CLINICAL", "PHARMACY", "BILLING", "SHARED_CARE")
LOCAL = {k: os.environ[k] for k in ("HOME", "PATH", "USER", "TMPDIR", "DOCKER_HOST", "DOCKER_CONTEXT") if k in os.environ}


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def credentials(create=False):
    os.umask(0o077)
    require(not STATE.parent.is_symlink() and not STATE.is_symlink(), "Unsafe state path")
    if create:
        STATE.mkdir(parents=True, mode=0o700, exist_ok=True)
    require(STATE.is_dir() and STATE.stat().st_mode & 0o077 == 0, "Run init or fix connected directory permissions")
    result = {}
    for name in (*DB_USERS, "session", *ROLES):
        path = STATE / (name + ".key")
        if create and not path.exists():
            with path.open("x") as out:
                out.write(secrets.token_hex(32) + "\n")
        require(not path.is_symlink() and path.is_file() and path.stat().st_mode & 0o077 == 0, "Missing or insecure connected credential")
        value = path.read_text().strip()
        require(len(value) == 64 and all(c in "0123456789abcdef" for c in value), "Invalid local credential")
        result[name] = value
    require(len(set(result.values())) == len(result), "Credentials must be distinct")
    demo = STATE / "demo-password.key"
    require(not demo.is_symlink(), "Unsafe demo password path")
    if demo.exists():
        require(demo.is_file() and demo.stat().st_mode & 0o077 == 0, "Demo password file must be private")
        password = demo.read_text().strip()
        require(0 < len(password.encode()) <= 128 and "\n" not in password, "Invalid demo password")
        result["demo_password"] = password
    return result


def provider_config():
    settings = {}
    for name in (".env", ".env.local"):
        path = ROOT / name
        if path.is_file():
            for line in path.read_text().splitlines():
                k, _, v = line.partition("=")
                if v.strip() and not k.strip().startswith("#"):
                    settings[k.strip()] = v.strip().strip("'\"")
    settings.update(os.environ)
    # Deliberately omit developer DB URLs, fixture flags, model aliases and unrelated keys.
    cfg = {key: settings[key] for key in ("MEKO_API_KEY", "NEBIUS_API_KEY", "NEBIUS_MODEL",
           "MEKO_CALL_BUDGET") if settings.get(key)}
    ids = set()
    for patient in ("P101", "P102"):
        fields = [f"{patient}_{domain}_DATAPACK_ID" for domain in PACKS]
        if patient == "P102" and not any(settings.get(k) for k in fields):
            continue
        for key in fields:
            try:
                value = uuid.UUID(settings.get(key, ""))
            except ValueError:
                raise SystemExit(f"Missing or invalid {key}") from None
            require(value.int and value not in ids, "Pack IDs must be distinct and nonzero")
            ids.add(value)
            cfg[key] = str(value)
    return cfg


def db_url(keys, user, port):
    return f"postgres://{user}:{keys[user]}@127.0.0.1:{port}/chartlock_integration"


def process_env(keys, providers, port, action):
    # Never pass the owner URL to the API or the app's login/LLM keys to the worker.
    env = dict(LOCAL, CHARTLOCK_MODE="integration", RUST_LOG="warn")
    env.update({k: v for k, v in providers.items() if k.endswith("_DATAPACK_ID")})
    if action == "init":
        env["MIGRATION_DATABASE_URL"] = db_url(keys, DB_USERS[0], port)
        return env
    env.update({k: providers[k] for k in ("MEKO_API_KEY", "MEKO_CALL_BUDGET") if k in providers})
    if action == "publish":
        env["PUBLISHER_DATABASE_URL"] = db_url(keys, DB_USERS[2], port)
    else:
        env.update(DATABASE_URL=db_url(keys, DB_USERS[1], port), SESSION_SECRET=keys["session"],
                   API_BIND_ADDR="127.0.0.1:18081", WEB_ORIGIN="http://127.0.0.1:13001",
                   LLM_PROVIDER="nebius", NEBIUS_API_KEY=providers["NEBIUS_API_KEY"])
        if "NEBIUS_MODEL" in providers:
            env["NEBIUS_MODEL"] = providers["NEBIUS_MODEL"]
        if "demo_password" in keys:
            env["CHARTLOCK_DEMO_LOGIN_SHA256"] = hashlib.sha256(keys["demo_password"].encode()).hexdigest()
        else:
            for role in ROLES:
                env[f"CHARTLOCK_{role.upper()}_LOGIN_SHA256"] = hashlib.sha256(keys[role].encode()).hexdigest()
    return env


def postgres(keys, temporary=False):
    name = PG if not temporary else PG + "-" + secrets.token_hex(8)
    docker = ["docker"]
    def run(*args, **kwargs):
        return subprocess.run(docker + list(args), env=LOCAL, check=True, capture_output=True, **kwargs)
    names = run("ps", "-a", "--format", "{{.Names}}").stdout.decode().splitlines()
    if name not in names:
        storage = ["--rm", "--tmpfs", "/var/lib/postgresql/data"] if temporary else [
            "--volume", "chartlock-connected-pgdata:/var/lib/postgresql/data"]
        subprocess.run(["docker", "run", "-d", *storage, "--name", name,
                        "--label", "chartlock.mode=integration", "-p", "127.0.0.1::5432",
                        "-e", "POSTGRES_USER=chartlock_admin", "-e", "POSTGRES_PASSWORD",
                        "-e", "POSTGRES_DB=chartlock_integration", "postgres:16-alpine"],
                       check=True, env=dict(LOCAL, POSTGRES_PASSWORD=keys[DB_USERS[0]]),
                       stdout=subprocess.DEVNULL)
    else:
        require(run("inspect", "--format", '{{index .Config.Labels "chartlock.mode"}}', name).stdout.strip()
                == b"integration", "Unexpected container")
        run("start", name)
    try:
        for _ in range(100):
            if subprocess.run(["docker", "exec", name, "pg_isready", "-h", "127.0.0.1",
                               "-U", DB_USERS[0], "-d", "chartlock_integration"], env=LOCAL,
                              capture_output=True).returncode == 0:
                break
            time.sleep(.2)
        else:
            raise SystemExit("Postgres did not become ready")
        # Pre-create restricted logins so initial migrations never use demo passwords.
        sql = "".join(f"SELECT 'CREATE ROLE {u} LOGIN NOSUPERUSER NOBYPASSRLS PASSWORD ''{keys[u]}''' "
                      f"WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname='{u}') \\gexec\n"
                      for u in DB_USERS[1:])
        run("exec", "-i", name, "psql", "-X", "-v", "ON_ERROR_STOP=1", "-U", DB_USERS[0],
            "-d", "chartlock_integration", input=sql.encode())
        return name, db_port(name)
    except BaseException:
        if temporary:
            run("stop", "-t", "1", name)
        raise


def db_port(name):
    address = subprocess.check_output(["docker", "port", name, "5432/tcp"], env=LOCAL).decode().strip()
    require(address.startswith("127.0.0.1:"), "Expected loopback database")
    return int(address.split(":")[1])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["check", "verify", "init", "api", "publish", "web", "copy-key"])
    parser.add_argument("role", nargs="?", choices=ROLES)
    parser.add_argument("--allow-provider", action="store_true")
    args = parser.parse_args()
    if args.action == "copy-key":
        if not args.role:
            parser.error("Choose clinical, pharmacy or billing")
        # Only copy an existing demo login. Never print it or put it in argv.
        keys = credentials()
        key = keys.get("demo_password", keys[args.role])
        subprocess.run(["/usr/bin/pbcopy"], input=key.encode(), check=True, env=LOCAL)
        print(f"Copied the {args.role} sign-in key. Clear the clipboard after signing in.")
        return
    if args.role:
        parser.error("A role is only used with copy-key")
    if args.action == "web":
        os.chdir(ROOT / "web")
        os.execvpe("node", ["node", "node_modules/next/dist/bin/next", "dev", "--hostname", "127.0.0.1", "--port", "13001"],
                   dict(LOCAL, NEXT_TELEMETRY_DISABLED="1", NEXT_PUBLIC_API_BASE_URL="http://127.0.0.1:18081"))
    cfg = provider_config()
    if args.action in ("check", "api", "publish", "verify"):
        require(cfg.get("MEKO_API_KEY"), "Missing MEKO_API_KEY")
        if args.action not in ("publish", "verify"):
            require(cfg.get("NEBIUS_API_KEY"), "Missing NEBIUS_API_KEY")
    if args.action == "check":
        print("Local configuration present. Provider access and pack ownership are unverified.")
        return
    if args.action != "init":
        require(args.allow_provider, "Provider access requires --allow-provider")
    if args.action == "verify":
        env = {k: v for k,v in cfg.items() if k.endswith("_DATAPACK_ID") or k == "MEKO_API_KEY"}
        env.update(LOCAL, CHARTLOCK_MODE="integration", MEKO_CALL_BUDGET=str(min(
            sum(k.endswith("_DATAPACK_ID") for k in cfg), int(cfg.get("MEKO_CALL_BUDGET", "35")))))
        subprocess.run([BIN / "chartlock-api", "--verify-connected-packs"], check=True, cwd=ROOT, env=env)
        return
    keys = credentials(args.action == "init")
    if args.action == "init":
        _, port = postgres(keys)
        command = [BIN / "chartlock-api", "--bootstrap-connected"]
    else:
        port = db_port(PG)
        command = [BIN / "chartlock-publisher", "--once"] if args.action == "publish" else [BIN / "chartlock-api"]
    subprocess.run(command, env=process_env(keys, cfg, port, args.action), check=True, cwd=ROOT)
    if args.action == "init":
        print("Local database initialized. Individual sign-in keys are in .local-state/connected/{clinical,pharmacy,billing}.key")


if __name__ == "__main__":
    main()
