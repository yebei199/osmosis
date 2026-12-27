// 听拍子的权重:要编的那个提交钉住了它的哈希,这里把那一份备好,交给构建容器。
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, renameSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { run } from "./exec.ts";
import type { Source } from "./source.ts";

/** 放权重的那个 Release。它不是一版软件,建的时候不能标成 latest。 */
const RELEASE = "beat-model";

const sha256 = (file: string) => createHash("sha256").update(readFileSync(file)).digest("hex");

/** 本机路径。缓存里没有就从 GitHub 下;内容对不上哈希就报错,不拿来编。 */
export function beatModel(source: Source): string {
  const [hash = "", name = ""] = readFileSync(join(source.dir, "crates/audio/beat-model.sha256"), "utf8").split(/\s+/);
  const dir = join(process.env.XDG_CACHE_HOME ?? join(homedir(), ".cache"), "osmosis-beat-model");
  const file = join(dir, `${hash}.onnx`);
  if (!existsSync(file)) {
    mkdirSync(dir, { recursive: true });
    const partial = `${file}.${process.pid}.partial`;
    const url = `https://github.com/${process.env.GH_REPO}/releases/download/${RELEASE}/${name}`;
    run(["curl", "-fsSL", "--retry", "5", "--speed-limit", "1000", "--speed-time", "20", "-o", partial, url]);
    renameSync(partial, file);
  }
  if (sha256(file) !== hash) throw new Error(`${file} 不是钉住的那份权重,删掉它再来`);
  return file;
}
