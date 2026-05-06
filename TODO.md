# 开发待办
- [ ] v键放大镜电影视角(就像mc的一样)
- [ ] 实体化动态方块
- [ ] 重力下落动画而不是直接跳变数据
- [ ] ui的文字可以被选区却不能被ctrl+c复制
- [ ] sun需要独立渲染管线, 至少从gizmos独立出来始终渲染而不是被gizmos切换

- [ ] gui控制完善与android按键完善

- [ ] 世界完善
  - [ ] 地形: 平原与高山地形
  - [ ] 自然生态: 森林, 草原, 海洋湖泊河流
  - [ ] 天气: 阳, 云, 雨, 雪
  - [ ] 增加树生成
  - [ ] 光源方块
  - [ ] 玻璃方块
  - [ ] 水方块

- [ ] 玩家完善
  - [ ] 增加玩家模型(capsule), 相机缩放: 由第三人称极远无极缩放到第一人称(可参考vox-sandbox:character实现)
  - [ ] 玩家碰撞体积
  - [ ] 增加玩家行走模式: 受到重力, 可以跳跃

- [ ] 生物
  - [ ] ...

- [ ] 战斗
  - [ ] 体素部件模型玩家升级
  - [ ] 装备: 剑, 法杖
  - [ ] 动画: 移动, 跑步, 跳跃, 飞行, 二连挥剑, 发射法术飞弹.

- [ ] 测试三端资源路径一致性问题.
- [ ] android触控需要适配, 看vox-sandbox, 抄它的操作区布局.
- [ ] web端需要deploy.sh部署到云端, 所以可能要升级为vite或者就是把dist给集中起来隔离, 但是deploy.sh直接上传dist
- [ ] 信息全量中文化: 注释, 提示信息等


## 进行中 / 待办 ⏳
- [ ] 性能监控与优化
  - [x] 空区块跳过
  - [x] 异步区块生成
  - [x] 后台单线程批量生成(worker_batch_columns: 32)
  - [x] 后台地形生成并行化（rayon 并行柱生成，meshing 仍串行）
  - [x] drawcalls优化
    - [x] drawcalls合批(region mesh 按区域合并为单次 draw call)
  - [x] 视锥体剔除
    - [x] 修复视锥体 AABB 测试方向(最近点法→最远点法)
  - [x] 距离裁剪
    - [x] 主渲染 pass: fog_far 距离裁剪(AABB中心)
    - [x] 阴影 pass: shadow_max_distance 距离裁剪
  - [x] 核心数据结构重构
    - [x] chunks: Vec→HashMap, O(n)扫描→O(1)查找
    - [x] dirty_chunks: Vec→HashSet, 去重防重复重建
    - [x] region_index: HashMap反向索引, upload从O(n×m)→O(k)
    - [x] non_air_count: ChunkState缓存, 避免运行时重复统计
  - [x] 双轨重建优化
    - [x] 快轨限流阀: fast_track_max_per_frame=16
    - [x] 慢轨去重: rebuilt_columns HashSet避免重复计算
  - [x] 帧内CPU耗时诊断
    - [x] update/rebuild/upload/begin_render/gizmos/world/egui/submit分阶段计时
    - [x] 每60帧输出平均耗时日志
  - [x] 配置绑定优化
    - [x] max_terrain_height slider上限动态绑定world_height_blocks
  - [ ] 遮挡剔除


## 已完成(倒序) ✅
- [x] bias ui动态配置
- [x] dda还是有bug会穿透方块 在玩家交互7 pos[16.6 13.3 0.9] yaw39 pitch19 会穿过瞄准的19 11 4 跑到 20 10 5
- [x] 方块动态：挖掘、放置、重力方块坠落
  - 鼠标左键破坏焦点方块，右键在相邻面放置石头
  - DDA 射线返回命中面，精确计算放置位置
  - 破坏后同列土壤受重力影响，下落到最近实体方块上方
  - dirty chunk 机制：修改后自动重建 mesh 并更新 GPU
- [x] 多层噪声地形（Simplex + fbm octave 叠加）
  - 自研 2D Simplex 噪声（零外部依赖）
  - frequency / lacunarity / persistence / octaves / seed / amplitude 参数化
  - Settings "世界"Tab 可实时调整并应用重生成
- [x] settings内容需要滑动布局
- [x] settings内容需要参考vox-sandbox做成分tab页
- [x] 日夜循环默认不自动步进时间，可配置变量开启步进，拖拽条拉动 0-24 小时
- [x] settings内容需要滑动布局
- [x] 方块渲染大小可配置
- [x] 交互距离配置与动态调整拖拽条
- [x] android适配: 
  1. 窗口配置andorid不显示, 
  2. 摇杆滑动到监视信息上就被抢事件了导致滑不动
  3. 滑屏转视角和摇杆操作有多指触控冲突问题
  4. android resume黑屏问题, 在移到后台回来时, 在息屏点亮回来时
- [x] f11切换窗口化和全屏
- [x] 颜色随机（shader 按坐标 hash 细微色差）
- [x] 相机恢复 `(-2, 12, -2)` 看向 `(2, 12, 2)`
- [x] 区块边界线（F3+G 风格黄色线框，按键 G 切换）
- [x] 雾效（smoothstep 雾，隐藏远景截断）
- [x] DDA 射线 + 焦点线框高亮
- [x] egui 性能开关面板
- [x] 日夜循环（时间自动推进，太阳方向/光照变化）
- [x] 区块边界方块网格线和红蓝线没有复刻（注意仅侧面顶底不需要）
- [x] 区块边界轮廓和焦点轮廓框线都太细，需要加粗一点点
- [x] 汉堡菜单快捷键tab, 按下tab解锁光标并拉出settings, 点x推回并锁定光标
- [x] 增加雾效距离动态控制拖拽条现在的雾默认太远了根本无感
- [x] 拖拽条动态调整xz区块数, 世界高度限制maxHeight, 以及地形生成高度极值
- [x] 字体配置变量切换, 默认字体大小定义: 默认ui字体大小, 默认调试字体大小(监视信息用)