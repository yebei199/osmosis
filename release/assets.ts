// 桌面 Release 的四份资产:编译、校验、压缩、算哈希,落在 dist/release/<tag>/。
//
// 名字与内容约定是对外契约:nixos_config 的 pin 与 rollout.sh 都照它们取。
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { beatModel } from "./beat-model.ts";
import { compile, recipe, type Stats } from "./compile.ts";
import { run } from "./exec.ts";
import type { Source } from "./source.ts";

const BINARY = "osmosis-desktop-x86_64-linux.zst";
const ENTRY_FILES = ["io.github.osmosis.desktop", "io.github.osmosis.svg"];
export const SUMS = "sha256sums.txt";
const SUMMED = [BINARY, ...ENTRY_FILES];
const DESKTOP = [...SUMMED, SUMS];
export const apkName = (tag: string) => `osmosis-android-arm64-${tag.slice(1)}.apk`;
export const assetNames = (tag: string) => [...DESKTOP, apkName(tag), `${apkName(tag)}.sha256`];

/** 资产名 → 十六进制 sha256。 */
export type Hashes = Map<string, string>;
export type Build = { dir: string; hashes: Hashes; stats: Stats; reused: boolean };

const root = resolve(import.meta.dirname, "..");
const outputDir = (tag: string) =>
  join(process.env.RELEASE_DIR ? resolve(process.env.RELEASE_DIR) : join(root, "dist/release"), tag);

export const apkChecksum = (name: string, hash: string) => `${hash}  ${name}\n`;

const sha256 = (file: string) => createHash("sha256").update(readFileSync(file)).digest("hex");

export function parseSums(text: string): Hashes {
  return new Map(
    text
      .split("\n")
      .filter(Boolean)
      .map((line) => {
        const [hash = "", name = ""] = line.split(/\s+/);
        return [name, hash];
      }),
  );
}

/** 只看构建没报错不够:下面四样漏掉时构建照样成功,错在产物里。 */
export function verify(binary: string, model: string): void {
  const bytes = readFileSync(binary);
  const online = process.env.OSMOSIS_API_BASE ?? "";
  if (!bytes.includes(online) || bytes.includes("http://127.0.0.1:3000"))
    throw new Error(`产物烘的地址不对:应该有 ${online},不该有本机地址`);
  // slint mcp_server 启动时打印的监听行,编了 slint/mcp 才有。
  if (!bytes.includes("Slint MCP server listening on http://"))
    throw new Error("产物没有编进 MCP server:--features mcp 没生效");
  // app.slint 根组件的类型名,嵌了调试信息才会写进二进制。缺了它端口照样通,元素树却是空壳(#99)。
  if (!bytes.includes("MainWindow"))
    throw new Error("产物没有嵌元素调试信息:SLINT_EMIT_DEBUG_INFO 没生效");
  if (!bytes.includes(readFileSync(model)))
    throw new Error("产物没有编进听拍子的权重:OSMOSIS_BEAT_MODEL 没生效");
}

type Record = { recipe: string; stats: Stats };

/** 上次编好的。build.json 对得上这次的提交与配方才认,资产照样重算哈希。 */
export function existing(source: Source): Build | undefined {
  const dir = outputDir(source.tag);
  if (!existsSync(join(dir, "build.json"))) return undefined;
  const record: Record = JSON.parse(readFileSync(join(dir, "build.json"), "utf8"));
  if (record.recipe !== recipe(source)) return undefined;
  const hashes = new Map(DESKTOP.map((name) => [name, sha256(join(dir, name))]));
  for (const [name, hash] of parseSums(readFileSync(join(dir, SUMS), "utf8")))
    if (hashes.get(name) !== hash) throw new Error(`${join(dir, name)} 被改过,删掉 ${dir} 再来`);
  return { dir, hashes, stats: record.stats, reused: true };
}

/** 编一份新的。全部做完才改名到位,中途断掉不会留下看着完整的目录。 */
export function build(source: Source): Build {
  const dir = outputDir(source.tag);
  const partial = `${dir}.partial`;
  rmSync(partial, { recursive: true, force: true });
  mkdirSync(partial, { recursive: true });

  // 配方在开编前算:编译期间有人改了 release/,记下的也得是这次真正用的那份。
  const recipeUsed = recipe(source);
  const model = beatModel(source);
  const stats = compile(source, model, partial);
  const binary = join(partial, "osmosis-desktop");
  verify(binary, model);
  run(["zstd", "-q", "-19", "-o", join(partial, BINARY), binary]);
  rmSync(binary);
  for (const name of ENTRY_FILES) copyFileSync(join(source.dir, "assets", name), join(partial, name));
  const sums = SUMMED.map((name) => `${sha256(join(partial, name))}  ${name}\n`).join("");
  writeFileSync(join(partial, SUMS), sums);
  const record: Record = { recipe: recipeUsed, stats };
  writeFileSync(join(partial, "build.json"), JSON.stringify(record));

  rmSync(dir, { recursive: true, force: true });
  renameSync(partial, dir);
  const hashes = new Map([...parseSums(sums), [SUMS, sha256(join(dir, SUMS))]]);
  return { dir, hashes, stats, reused: false };
}

/** 在同一台构建机上串行编签名 APK。直接指定桌面使用的提交,不再解析一次 tag。 */
export function addApk(source: Source, build: Build): void {
  const name = apkName(source.tag);
  const file = join(build.dir, name);
  run(["bash", join(import.meta.dirname, "remote-build.sh"), source.commit, process.env.OSMOSIS_API_BASE!, file]);
  run(["bash", join(import.meta.dirname, "verify-apk.sh"), file]);
  const hash = sha256(file);
  writeFileSync(`${file}.sha256`, apkChecksum(name, hash));
  build.hashes.set(name, hash);
  build.hashes.set(`${name}.sha256`, sha256(`${file}.sha256`));
}
