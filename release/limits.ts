// 桌面构建能用多少资源。依据是 2026-12-27 在 pc3(28 核、31 GiB)上用 v0.6.0 冷编的实测。
export const CONTAINER_NAME = "osmosis-release-build";

/**
 * 容器的内存上限,也是向 heavy-run 预留的数:两处取同一个值。
 *
 * 实测进程自己最多占 6.8 GiB(9 个 rustc 并行时,不是最后的 fat LTO),连文件缓存峰值 7.8 GiB。
 * 取 9 GiB,留约三成余量(这个上限下冷编过一遍,没有被杀的进程),同时还放得下另一个默认大小(9.3 GiB)的任务,预算是 18.7 GiB。
 */
export const MEMORY = "9G";

/** 28 核的三分之一,与 heavy-run 给共享任务的份额一致。cargo 按它定并行数,内存峰值也随它涨。 */
export const CPUS = 9;

/** 冷编 7 到 9 分钟;其余留给机器忙、网络慢的时候。只管容器,不含排队。 */
export const LIFETIME = "1h";

/** 冷编一份 2.1 GiB。依赖每大换一次最多再添这么多,攒到五份左右就清掉重来。 */
export const TARGET_CAP_MIB = 10_240;
