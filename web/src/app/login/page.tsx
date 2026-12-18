"use client";

import React, { useEffect, useState } from "react";
import { LoginScreen } from "@/components/workspace/LoginScreen";
import { api } from "@/lib/api";
import type { RuntimeMode } from "@/lib/types";

export default function LoginPage() {
  const [mode, setMode] = useState<RuntimeMode>("fixture");

  useEffect(() => {
    api
      .health()
      .then((h) => setMode(h.mode))
      .catch(() => setMode("fixture"));
  }, []);

  return <LoginScreen mode={mode} />;
}
