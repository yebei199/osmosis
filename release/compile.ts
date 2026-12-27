// 在 Ubuntu 24.04 的容器里编出桌面二进制。为什么在容器里、为什么在自己的机器上见 ADR 0048。
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { run } from "./exec.ts";
import { MEMORY } from "./limits.ts";
import type { Source } from "./source.ts";

export type Stats = { seconds: number; memoryPeakBytes: number; targetMiB: number };

const here = import.meta.dirname;
const IMAGE = "osmosis-desktop-builder";

/** 同样的提交、同样的配方,已经编好的产物才能沿用。 */
export function recipe(source: Source): string {
  const hash = createHash("sha256");
  for (const file of ["Dockerfile", "in-container.sh"]) hash.update(readFileSync(join(here, file)));
  hash.update(JSON.stringify([source.commit, process.env.OSMOSIS_API_BASE]));
  return hash.digest("hex");
}

/** 编出 `<out>/osmosis-desktop`,返回用时与资源。 */
export function compile(source: Source, model: string, out: string): Stats {
  const context = mkdtempSync(join(tmpdir(), "osmosis-builder-"));
  try {
    // 层缓存在时几秒就过;构建上下文是空目录,镜像里没有仓库的内容。
    run([
      "docker", "build", "--tag", IMAGE, "--build-arg", `TOOLCHAIN=${source.toolchain}`,
      "--file", join(here, "Dockerfile"), context,
    ]);
  } finally {
    rmSync(context, { recursive: true });
  }
  // 持有进程是本进程而不是 container.ts:本进程被杀时后者可能还活着。
  run([
    "heavy-run", "--mem", MEMORY, "--",
    "bun", join(here, "container.ts"), IMAGE, source.dir, model, out, String(process.pid),
  ]);
  return JSON.parse(readFileSync(join(out, "stats.json"), "utf8"));
}
