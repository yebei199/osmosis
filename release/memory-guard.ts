// 看着构建容器的内存。进程占满上限时内核不一定杀谁,而是反复丢掉程序页再从磁盘读回来:
// 编不动,整机磁盘也跟着卡(2026-12-27 发 v0.7.0 时空转了十分钟)。贴着上限一分钟不降就停掉它。
const FULL = 0.95;
const PATIENCE = 6;

export type Usage = { anon: number; limit: number };

/** 读 `memory.stat` 接着 `memory.max` 的内容。读不出来是 undefined。 */
export function parseUsage(text: string): Usage | undefined {
  const anon = Number(/^anon (\d+)$/m.exec(text)?.[1]);
  const limit = Number(/^(\d+)$/m.exec(text)?.[1]);
  return anon > 0 && limit > 0 ? { anon, limit } : undefined;
}

/** 每隔 `everyMs` 看一次,连着 PATIENCE 次贴着上限就调一次 `stop`。`peak` 是见过的进程内存最大值,字节。 */
export function guardMemory(read: () => string, stop: () => void, everyMs = 10_000) {
  let strikes = 0;
  let peak = 0;
  const timer = setInterval(() => {
    const usage = parseUsage(read());
    if (usage) peak = Math.max(peak, usage.anon);
    strikes = usage && usage.anon >= usage.limit * FULL ? strikes + 1 : 0;
    if (strikes < PATIENCE) return;
    clearInterval(timer);
    stop();
  }, everyMs);
  return { peak: () => peak, end: () => clearInterval(timer) };
}
