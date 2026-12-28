// GitHub 上的 Release:先建草稿,资产传齐、对过哈希才公开。应用内升级和 nixos_config 的 pin 都看
// latest release,公开的那一刻资产必须已经是全的。
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { apkChecksum, apkName, assetNames, type Build, type Hashes, parseSums, SUMS } from "./assets.ts";
import { attempt, capture, run } from "./exec.ts";

type Asset = { name: string; state: string; digest: string | null };
export type Release = { isDraft: boolean; assets: Asset[] };

export function assertCanWrite(): void {
  const repo = process.env.GH_REPO;
  if (capture(["gh", "api", `repos/${repo}`, "--jq", ".permissions.push"]) !== "true")
    throw new Error(`当前 gh 账号不能写 ${repo},用 gh auth switch 换一个`);
}

/** 只有 gh 明说没有才算没有:网络断了也当成没有的话,会对着已公开的版本再建一份。 */
export function findRelease(tag: string): Release | undefined {
  const r = attempt(["gh", "release", "view", tag, "--json", "isDraft,assets"]);
  if (r.code === 0) return JSON.parse(r.stdout);
  if (r.stderr.includes("release not found")) return undefined;
  throw new Error(`查不了 ${tag} 的 Release:${r.stderr.trim()}`);
}

/** Release 上与 want 对不上的资产。digest 是 GitHub 收完文件后自己算的;没传完的不算数。 */
function mismatched(tag: string, release: Release, want: Hashes): string[] {
  const got = new Map(release.assets.filter((a) => a.state === "uploaded").map((a) => [a.name, a.digest]));
  return assetNames(tag).filter((name) => got.get(name) !== `sha256:${want.get(name)}`);
}

/** 已公开的那份:本机编过就和本机的比,没编过就看它和自己的 sha256sums.txt 一不一致。返回它的哈希。 */
export function assertPublishedIntact(tag: string, release: Release, local?: Build): Hashes {
  const digest = (name: string) => release.assets.find((a) => a.name === name)?.digest?.replace("sha256:", "");
  let want = local && new Map(local.hashes);
  if (!want) {
    const sumsHash = digest(SUMS);
    if (!sumsHash) throw new Error(`${tag} 已经公开,却没有 ${SUMS}。不自动覆盖,请人看`);
    want = parseSums(capture(["gh", "release", "download", tag, "--pattern", SUMS, "--output", "-"]));
    want.set(SUMS, sumsHash);
  }
  const apk = apkName(tag);
  // 已公开的 APK 不重编。按 GitHub 实收的 APK 哈希还原校验文件,核对它的每一个字节。
  if (!local?.hashes.has(apk)) {
    const hash = digest(apk);
    if (!hash) throw new Error(`${tag} 已公开但缺 ${apk},请用 rollout 补包`);
    want.set(apk, hash);
    want.set(`${apk}.sha256`, createHash("sha256").update(apkChecksum(apk, hash)).digest("hex"));
  }
  const bad = mismatched(tag, release, want);
  if (bad.length > 0) throw new Error(`${tag} 已经公开,但这些资产对不上:${bad.join("、")}。不自动覆盖,请人看`);
  return want;
}

/** 让草稿上的全部资产与本机的一致。对得上的不重传,所以断了可以接着来。 */
export function uploadDraft(tag: string, build: Build): void {
  let release = findRelease(tag);
  if (!release) {
    run(["gh", "release", "create", tag, "--draft", "--verify-tag", "--title", tag, "--notes", "资产还在上传"]);
    release = findRelease(tag);
  }
  if (!release?.isDraft) throw new Error(`${tag} 的 Release 不是草稿,不往里传`);
  const missing = mismatched(tag, release, build.hashes);
  if (missing.length > 0)
    run(["gh", "release", "upload", tag, "--clobber", ...missing.map((name) => join(build.dir, name))]);
  const after = findRelease(tag);
  const bad = after ? mismatched(tag, after, build.hashes) : assetNames(tag);
  if (bad.length > 0) throw new Error(`传完读回来对不上:${bad.join("、")}。Release 还是草稿,重跑会接着传`);
}

/** 说明与公开是同一次修改,看得到这一版的人看到的就是完整的。 */
export function publishDraft(tag: string, notes: string): void {
  const dir = mkdtempSync(join(tmpdir(), "osmosis-notes-"));
  try {
    const file = join(dir, "notes.md");
    writeFileSync(file, notes);
    run(["gh", "release", "edit", tag, "--draft=false", "--verify-tag", "--notes-file", file]);
  } finally {
    rmSync(dir, { recursive: true });
  }
}
