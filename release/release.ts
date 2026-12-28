// 发桌面安装包和 APK:在本机编、本机传。用法与约定见同目录 README.md,为什么这样见 ADR 0048。
//
//   bun release/release.ts publish v0.7.0   # 编、传、公开(just release)
//   bun release/release.ts build v0.7.0     # 只编到 dist/release/<tag>/(just release-build)
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { addApk, build, type Build, existing, type Hashes } from "./assets.ts";
import { capture } from "./exec.ts";
import { assertCanWrite, assertPublishedIntact, findRelease, publishDraft, uploadDraft } from "./github.ts";
import { type ServerImage, waitForServerImage } from "./server-image.ts";
import { fetchSource, remoteCommit, type Source } from "./source.ts";

const SERVER_IMAGE = "ghcr.io/yebei199/osmosis-server";

const obtain = (source: Source): Build => existing(source) ?? build(source);

function readNotes(tag: string): string {
  const file = join(import.meta.dirname, `${tag}.md`);
  if (!existsSync(file)) throw new Error(`没有 release/${tag}.md。先写好这一版的说明再发`);
  return readFileSync(file, "utf8").trimEnd();
}

/** 说明正文、与上一版的比较链接、镜像 digest。 */
function fullNotes(tag: string, notes: string, previous: string, image: ServerImage): string {
  const compare = `[查看完整变更](https://github.com/${process.env.GH_REPO}/compare/${previous}...${tag})`;
  const server =
    "digest" in image
      ? `server-image-digest=${image.digest}\n\n${SERVER_IMAGE}@${image.digest}`
      : `服务端镜像缺席:${image.missing}`;
  return [notes, ...(notes.includes("/compare/") ? [] : [compare]), server].join("\n\n").concat("\n");
}

function summarize(source: Source, state: string, hashes: Hashes, built?: Build, image?: ServerImage): void {
  const lines = [`==> ${source.tag}(${source.commit.slice(0, 9)}) ${state}`];
  if (built) {
    const { seconds, memoryPeakBytes, targetMiB } = built.stats;
    lines.push(
      `    编译 ${Math.floor(seconds / 60)} 分 ${seconds % 60} 秒${built.reused ? "(沿用上次编好的)" : ""},` +
        `内存峰值 ${(memoryPeakBytes / 2 ** 30).toFixed(1)} GiB,target 卷 ${(targetMiB / 1024).toFixed(1)} GiB`,
      `    产物在 ${built.dir}`,
    );
  }
  for (const name of hashes.keys()) lines.push(`    ${hashes.get(name)}  ${name}`);
  if (image) lines.push("digest" in image ? `    ${SERVER_IMAGE}@${image.digest}` : `    服务端镜像缺席:${image.missing}`);
  console.log(`\n${lines.join("\n")}`);
}

async function publish(tag: string): Promise<void> {
  assertCanWrite();
  const source = fetchSource(tag);
  const release = findRelease(tag);
  if (release && !release.isDraft) {
    const local = existing(source);
    summarize(source, "早已公开,资产对得上,什么都没做", assertPublishedIntact(tag, release, local), local);
    return;
  }
  // 说明和上一版的 tag 都在开编之前拿到,免得编完了才停下。
  const notes = readNotes(tag);
  const previous = capture(["gh", "release", "view", "--json", "tagName", "--jq", ".tagName"]);

  const built = obtain(source);
  addApk(source, built);
  const image = await waitForServerImage(source.commit);
  uploadDraft(tag, built);
  if (remoteCommit(tag) !== source.commit) throw new Error(`编译期间 ${tag} 被挪到了别的提交,没有公开`);
  publishDraft(tag, fullNotes(tag, notes, previous, image));

  const published = findRelease(tag);
  if (!published || published.isDraft) throw new Error(`${tag} 还是草稿,公开没生效`);
  summarize(source, "已公开", assertPublishedIntact(tag, published, built), built, image);
}

function buildOnly(tag: string): void {
  const source = fetchSource(tag);
  const built = obtain(source);
  summarize(source, "只编没发", built.hashes, built);
}

const COMMANDS: Record<string, (tag: string) => void | Promise<void>> = { publish, build: buildOnly };

const [name = "", tag = ""] = process.argv.slice(2);
const command = COMMANDS[name];
process.env.GH_REPO ||= "yebei199/osmosis";
try {
  if (!command || !/^v\d+\.\d+\.\d+$/.test(tag)) throw new Error("用法:release.ts <publish|build> <v主.次.修>");
  if (!process.env.OSMOSIS_API_BASE) throw new Error("缺 OSMOSIS_API_BASE(要烘进去的线上地址),经 just release 跑");
  await command(tag);
} catch (error) {
  const { message, cause } = error as Error;
  console.error(`\n!! ${message}${cause ? `:${(cause as Error).message}` : ""}`);
  process.exitCode = 1;
}
