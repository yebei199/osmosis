# routes/covers

`GET /covers/depth`:一张网易云封面的远近图(`docs/adr/0049`)。答复的形状见 `server/README.md`。

- `covers.rs`:先后次序 —— 记着算不了的、存着的、现算。同一张图合成一次,全进程一次算一张,排队有上限。
- `cover.rs`:认地址、定对象键、取封面。客户端给的地址只留下路径,主机和参数由这里定。
- `engine.rs`:起 `osmosis-depth`,从外面给它设内存上限、优先级和时限,到点或没人等了就杀。
- `refused.rs`:哪些算不了,只在内存里。

不负责怎么算(仓库的 `depth/`),也不负责对象存储怎么连(`server::objects`)。
