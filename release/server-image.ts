// 服务端镜像由 GitHub 的 release.yml 编,这里只等它、取它的 digest。
//
// digest 从那次 run 的 artifact 里取,不查 ghcr:包是私有的,本机的 gh 登录没有 read:packages。
// artifact 按提交找到 run 才取,不会拿到同名 tag 从前那次的。
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { attempt, run } from "./exec.ts";

export type ServerImage = { digest: string } | { missing: string };

type Run = { databaseId: number; status: string; conclusion: string; url: string };

// 与 release.yml 里 server-image 的 timeout-minutes 一致:它自己都超时了,再等没有意义。
const WAIT_SECONDS = Number(process.env.RELEASE_IMAGE_WAIT_SECONDS ?? 30 * 60);
const POLL_SECONDS = 30;

function findRun(commit: string): Run | undefined {
  const r = attempt([
    "gh", "run", "list", "--workflow", "release.yml", "--event", "push", "--commit", commit,
    "--limit", "1", "--json", "databaseId,status,conclusion,url",
  ]);
  // 查询失败和还没排上一样处理:下一轮再问,总时长有上限。
  return r.code === 0 ? JSON.parse(r.stdout)[0] : undefined;
}

function readDigest(id: number): string | undefined {
  const dir = mkdtempSync(join(tmpdir(), "osmosis-digest-"));
  try {
    run(["gh", "run", "download", String(id), "--name", "server-image-digest", "--dir", dir]);
    // 空 digest 曾被钉进过 infra 清单(#101),所以要求完整的 64 位。
    return /@(sha256:[0-9a-f]{64})\b/.exec(readFileSync(join(dir, "digest-note.txt"), "utf8"))?.[1];
  } finally {
    rmSync(dir, { recursive: true });
  }
}

/** 等镜像那次 run 结束。镜像缺席不拖累桌面,所以这里不抛错,把原因交回去写进说明。 */
export async function waitForServerImage(commit: string): Promise<ServerImage> {
  const deadline = Date.now() + WAIT_SECONDS * 1000;
  for (;;) {
    const found = findRun(commit);
    if (found?.status === "completed") {
      if (found.conclusion !== "success") return { missing: `构建没成功(${found.conclusion}),见 ${found.url}` };
      try {
        const digest = readDigest(found.databaseId);
        return digest ? { digest } : { missing: `构建成功但没留下 digest,见 ${found.url}` };
      } catch (error) {
        return { missing: `构建成功但取不到 digest(${(error as Error).message}),见 ${found.url}` };
      }
    }
    if (Date.now() >= deadline)
      return { missing: `等了 ${WAIT_SECONDS / 60} 分钟还没好,见 ${found?.url ?? "仓库的 Actions 页"}` };
    console.error(`服务端镜像还没好(${found?.status ?? "还没排上"}),${POLL_SECONDS} 秒后再看`);
    await sleep(Math.min(POLL_SECONDS * 1000, deadline - Date.now()));
  }
}
