# ui

UI 层:界面的声明,以及界面与客户端领域(`app-core`)之间的双向绑定。本 crate 同时是
**组装点**:把 `api` 的请求函数、`audio` 的播放器注入 `app-core`,几者互不相识;依赖
方向单向,反向永久禁止(`docs/adr/0003`,CONTEXT.md「UI 层」)。平台入口(apps/*)
初始化好渲染后端后把控制权交给这里的 `run` / `run_with_renderer(s)`。

## 文件与子目录

src/ 下按职责分成五个目录,哪一组负责什么见 `src/README.md`;下面按话题记的是
各处**为什么这么做**,不是目录索引。

- `slint/app.slint`:整个界面的声明。一层导航(宽版式带字侧栏、紧凑版式底栏,
  `docs/adr/0036`)、宽/紧凑两种版式(由宽度决定,`docs/adr/0007`)、**窗口级那一根
  控制条**(所有目的地共用一个实例,有歌就在),以及从控制条封面展开的播放页覆层(CONTEXT.md「播放页」),
  覆层分层合成:流动背景 → 3D 场景(铺满整窗)→ 歌名与歌词 → 复用 `PlayerBar` 的
  功能层(`docs/adr/0010`、`docs/adr/0046`)。场景画的是用户选的那个**效果**:化字
  (默认)、声音地形(`docs/adr/0047`)或封面实物(`docs/adr/0041`),右上角的药丸开菜单切换,选择跟着设备落盘
  (`src/viz/effect.rs`)。封面与歌词怎么分地方由 `slint/playpage.slint` 算(`docs/adr/0046`),封面的
  中心与边长写进 `Viz.placement`,化字的字摆在哪、多大、显几成写进 `Viz.word-stage`,render3d 照做,
  `.slint` 不平移那张图。化字下字是粒子拼的,界面另摆一份看不见的当前句给读屏。曾经的世界空间标注卡与遮挡层已删。
  无 GPU 端场景与流动背景都是空图,自动退回只剩糊封面的形态。
- `slint/hero.slint`:海报。底是显卡画的一整张图(流动的底色加跟着音乐动的网点),没有显卡的端
  退回静止的网点蒙版。这里把展开时的几何与指针写进 `Poster`,渲染循环照着画
  (`docs/adr/0044`)。
- `slint/musicnav.slint`:九个一级目的地的条目表(`Destinations`,编号即
  `Shell.destination`)与侧栏行、「更多」面板,外加搜索结果的三个页签。编号沿用原音乐
  分区的 id,与摆放顺序分开 —— Rust 侧与测试里按编号判目的地的地方有几十处。
- `slint/theme.slint`:色板。**界面上每一个颜色都从 `Theme` 取,不在别处写死** ——
  在此之前它们散在 9 个文件里,133 处、67 种,其中 48 种只出现一次。20 个语义 token,
  深浅两列(`Theme.dark` 切换);强调色的三种状态由 `accent` 派生,不各给一个名字。
  三族表面刻意分开:常驻界面、沉浸层(播放页压在场景上的那块底)、错误横幅。
  两处**不**走色板:unicat 日夜开关的像素(它自己在 CPU 上算)、帧率读数。见 `docs/changelog/2026/08/theme-palette.md`。
- `slint/playerbar.slint`:播放控制条,**全应用唯一的一条,且只有一种形态**
  (`docs/adr/0029`)。两处实例:窗口里那根(所有目的地共用)与播放页覆层那根;
  `immersive` 只决定配色走不走沉浸色,不参与任何几何。缩小形态与三面轮换都已退场
  —— 共用一份源码不等于长得一样,那些开关交叉出过六种几何。主条只放高频核心,
  其余住抽屉。封面兼任播放页的进出口。进度细轨恒常驻:翻面可以藏起一簇键,
  不能藏起能力。
- `slint/drawer.slint`:从控制条向上展开的那一层 —— 喜欢、评价、下载、输出设备,以及条上摆不下的
  随机、循环、音量。**到处同一层**,行数只看条有多宽,不随页面变。行高在 `DrawerMetrics` 里,条身要在抽屉
  实例化之前就知道它多高(抽屉长在 `if` 里,条件子元素引用不到、也不贡献
  preferred 尺寸)。开关的开合由填充底色加右侧文字表达,不靠图标明暗 ——
  深色档下那点亮度差是不可分辨的。
- `slint/glass.slint`:播放条与抽屉共用的那块毛玻璃;颜色在 `theme.slint` 的 `Glass`,画不出背景模糊的端底不透明。
- `slint/listview.slint`:自家的按需列表,视口与自己一样大,带右边距里的滚动条;标准库那个右边与底下各短 12px。
- `slint/tail.slint`:列表最后一行之后留的空怎么拆成空行,给从播放条底下滚过去的那几种列表用。
- `slint/controls.slint`:跨形态复用的积木 —— `PlayKey`(实底播放键)与 `OutputStrip`(输出设备区,抽屉与个人页共用)。
- `slint/progress.slint`:横向进度条与音量。两者共用「按下即拖、松手才喊」的手势
  (音量除外:每动一下就该听见)。细轨档的 `pinned` 是给触屏的:手机没有悬停,
  要指过来才现形的轨道在那里等于不存在。
- `slint/tracklist.slint` / `playlists.slint` / `artists.slint`:三列可滚的行。都是
  `ListView`(而非 `Flickable` + `for`)—— 歌单详情能到近千行,全量实例化配上每行
  一张封面就是 GB 级内存。代价是 ListView 没有 `spacing`,行间那 4px 由卡片上下
  各让 2px 让出来。
- `slint/lyrics.slint`:歌词栏。拿到的是整首歌词与当前行号,排成一张长条,换句时整条往上走;
  透明度与大小都从「离当前句那条线多远」算出来。远处的模糊是一行盖一块 `backdrop-blur`,只有
  `Glass.available` 的端才叠。拖动与滚轮只是翻看,不碰播放进度;松手三秒回到跟随。
- `src/lib.rs`:crate 门面。`build_ui` 完成绑定(头一件是接上按需渲染的唤醒入口);
  帧驱动在 `src/runtime/`:`run_with_renderers` 把渲染通知回调当帧泵,`FrameLoop`
  驱动海报的底、播放页场景与流动背景,按它们交回的需求决定要不要下一帧
  (按需渲染,`docs/adr/0035`)。
- `src/music.rs`:音乐页绑定。搜索/每日/红心、队列点播、控制条、自动续播、
  下一首的预取(判据 `should_prefetch`,认领判据 `take_prefetched`)、
  开机自检,以及播放页元数据(歌名/歌手/封面/歌词)的推送。显示格式化都在这层做。
  进度与音量也在这里接:音量每动一下就存回本地设置(`api::settings`),
  而**跳转是异步的** —— `bind_seek` 只把请求送到解码线程并立刻挂上「缓冲中」,
  落地与失败由每秒那趟轮询从 `audio::SeekState` 上取(`push_seek_state`)。
  `LyricFeed` 是歌词的取用口:行表随换歌整批替换并递增代际,`runtime/lyric_push.rs` 每帧问它,
  代际变了才把整首推给界面,换句只推行号。化字要的整首(带时刻)也从它取,同样换了一份才给。新歌的歌词还在路上时它说「还不知道」,不说「没有」:
  播放页据此决定封面要不要挪。
- `src/theme.rs`:明暗主题那一位布尔值住在哪。颜色本身全在 `slint/theme.slint`,
  这里只负责开局从 `api::settings` 恢复、拨一下写回去 —— 跟着设备走,不跟着账号
  (与音量同一条理由)。唯一入口是设置页(unicat 日夜开关当主视觉 + 跟随系统单列,
  #68 起控制簇不再有主题键),控件自己不置位,`Theme.dark` 的唯一写入方是这儿。
- `src/media.rs`:系统媒体控件的接缝(CONTEXT.md「系统媒体控件」)。定义
  `NowPlaying` / `MediaCommand` / `MediaHooks` / `MediaControls`,后端由平台入口注入
  (`docs/adr/0020`)—— zbus 那份在 apps/desktop,JNI 那份在 apps/android。换算全在
  这一侧做完:`Play` 与 `Toggle` 的区分、相对跳转换成绝对位置、绝对位置换成 `seek`
  要的比例、`SetShuffle` 那个绝对值换成界面上唯一那个切换回调,后端因此不必记住
  任何状态。封面给两份(CDN 链接给 MPRIS,裸像素给安卓
  转 Bitmap),两份 ui 本来都攥着。`Bridge` 负责去重:推送搭 1Hz 的续播轮询,
  不去重的话一首歌要往外发两百多次内容相同的状态变更。`dispatch` 把外面按的键
  翻成 `.slint` 的回调 —— 只调回调、不碰状态,那一套规矩在 `music::bind_controls`
  里已经有了,重写一遍就会长歪。
- `src/music/download.rs`:把一首歌下到本机(统一 mp3)。与媒体控件同一个接缝
  形状 —— `DownloadStore` / `DownloadCommit` 在这里,实现由平台入口注入
  (安卓那份走 MediaStore,住在 `apps/android`;桌面那份下一期),没人注入就是
  这一端不支持下载。字节由 `api::download` 流式送来,**写完才提交**:服务端一旦
  发出 200 就没有回头改状态码的余地,截断的响应与正常的长得一样,不先写进一个
  待定条目的话,断网会在音乐库里留下一首放到一半就停的歌。进行中那句是投影
  (`Shell.download-text`,唯一写者是本模块),完成与失败那两句走 `crate::notice`
  ——分法见那个模块开头。入口两个:曲目行长按菜单、控制条抽屉里那一行。
- `src/viz.rs`:显卡画面的 seam 数据与音频载荷的取帧 helper。`Painter`(`src/viz/painter.rs`)
  是平台入口要实现的那一面:三块画面各一个方法,入参是 POD 控制量,出参是 `Painted`(图,与还没收住没有),
  实现在 `apps/viz_seam.rs`。wasm 侧数据源恒空,取帧代码
  无平台判断。
- `src/progress.rs`:进度的格式化与换算。`progress_text` / `ratio` 把位置和
  总长排成一行字与一个比例,`seek_target` 是 `ratio` 的逆 —— 总长不知道或比例
  非有限时给 `None` 而不是 0 秒:前者是"倒回开头",后者会让
  `Duration::from_secs_f64` 直接 panic。
- `src/pages/account.rs`:登录页绑定,以及"这次失败该说哪句话"。会话失效由
  `handle_session_expiry` 统一处理,任何一条路由拿到 `unauthorized` 都走它。
- `src/imagery/cover.rs`:封面字节 → `slint::Image`。`decode` 出原分辨率(播放页那张大图
  要它),`decode_thumbnail` 按给定边长出小图(曲目行 96px,歌单卡 320px)。
  封面 CDN 会过期给回 HTML 页,失败路径按常态处理,返回 `None` 不 panic。仅原生编译。
- `src/imagery/artwork.rs`:歌单封面表。内存 → 磁盘 → CDN 三级,卡片滑进可见区才取。
  平台歌单自己的封面按歌单 id 落盘(CDN 会换 URL),借第一首歌的按 URL 落盘(歌会换)。
  回填按来源与 id 重扫模型,不按下标 —— 图回来时列表可能已经换了一批。
- `src/imagery/thumbnail.rs`:曲目行的缩略图。与 `artwork` 是**两套**,差别在键:这边按
  封面 URL 存,因而一张专辑封面被十几首歌共用时只取一次、只占一份。行滑进可见区
  才取(信号来自 `tracklist.slint` 的 `changed wanted`,ListView 复用实例不重跑
  `init`),滚动停 150ms 才发请求且只发最后一批,内存 512 张 LRU。磁盘那一层按 URL
  的 blake3 存在 `covers/tracks/`,由 `api::sweep_track_artwork` 在启动时按 mtime
  削回上限 —— URL 会换,不削就只涨不减。仅原生编译。
- `src/library/liked.rs`:红心集合。服务端的曲目不带"喜不喜欢",取一次全量标识
  存成集合,推行时本地比对。
- `src/library/playlist.rs`:歌单的读与写绑定 —— 建、改名、删、批量加、移除。
  哪些歌单可写由 `is_editable` 判(平台歌单只读)。
- `src/pages/search.rs`:搜索的三个页签(单曲/歌手/歌单)。关键词记在 Rust 侧,
  因为输入框长在一个 `if` 里,Rust 引用不到它。
- `src/sync/link.rs`:信令连接的界面接线(仅原生)。本机身份、信令地址、设备名册、
  连接失败与版本对不上的提示。播放组那一侧在 `src/sync/group.rs`。
- `src/motion.rs`:「动态效果」开关(关掉 = 减弱动效,`Motion.calm` 跟着 `Shell.motion-on`)
  与设置页日夜开关的驱动器。开关是 unicat-switch(git 依赖,`docs/adr/0040`),像素在 CPU
  上画,`Driver` 只在弹簧动时开定时器、每拍加一次 `DayNight.tick`,空闲零帧。
- `src/runtime/frame_stats.rs`:诚实即时帧率计,运行期 `OSMOSIS_FPS` 开关。
- `fonts/`:界面唯一的字族 Osmosis Sans(Figtree + Noto Sans CJK SC,tnum 冻进数字),
  `desktop/` 合并了按标准字符集裁的中日韩子集,`android/` 只有拉丁、中文走系统字体;
  build.rs 按目标平台把 `@osmosis-fonts` 指到其一。重生成走 `just font-subset`
  (`fonts/build.py`),`tests/fonts.rs` 守着族名、字重、等宽数字与硬编码文案的覆盖。
- `tests/banner.rs`:断流横幅的界面行为,无头跑(`i-slint-backend-testing`
  的软件后端 + 模拟时钟,不要窗口也不要显卡)。补的是纯函数够不着的那一半 ——
  文案对不对是 `describe_stream_loss` 的事,看不看得见是 `.slint` 里那句
  `if root.banner-text != ""` 的事。
- `tests/thumbnail.rs`:曲目行封面槽位的界面行为,同样无头跑。其中
  `a_long_list_only_renders_what_fits` 守的是虚拟化本身 —— 退回全量渲染不会报错,
  只会让内存悄悄涨上去。
- `build.rs`:slint-build 编译 `.slint`。debug 档一律带元素调试信息 ——
  `ElementHandle` 与 Slint MCP 的元素树都以它为前提,而少了它两者不报错、
  只是查不到任何元素。release 不带。**安卓装机同理**:APK 的 native 库默认
  走 release,所以开发装机要用 `just mcp-android`(它把 `PROFILE=debug` 传给
  xtask),否则手机上 MCP 只截得到图、查不到元素,驱动界面只能量坐标。
  发布件走 `just android-build`。
