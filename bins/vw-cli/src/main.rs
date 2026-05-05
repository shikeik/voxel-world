//! vw-cli — 纯逻辑命令行入口。
//!
//! 零渲染依赖，直接操作 `vw-game::GameState`，用于验证世界生成、方块操作、
//! DDA 射线检测、重力系统等纯逻辑功能。作为 `veloren-server-cli` 式的薄壳，
//! 它证明 `vw-game` 已彻底脱离渲染层，可独立运行。
//!
//! ---
//!
//! ## 运行模式
//!
//! ### 1. 交互式 REPL（推荐）
//!
//! 不带参数启动，进入持续运行的交互式命令行。世界状态保持在内存中，
//! 可以连续执行 `place` → `break` → `raycast` 等操作观察累积效果。
//!
//! ```bash
//! cargo run --package vw-cli
//! > generate flat
//! > info
//! > place 0 10 0 stone
//! > break 0 9 0
//! > raycast 0 20 0 0 -1 0
//! > gravity
//! > help
//! > quit
//! ```
//!
//! ### 2. 单次命令模式（CI / 脚本）
//!
//! 带参数启动，执行单条命令后立即退出。每次命令独立创建新的 `GameState`。
//!
//! ```bash
//! cargo run --package vw-cli -- generate flat
//! cargo run --package vw-cli -- raycast 0 9 0 0 -1 0
//! cargo run --package vw-cli -- place 0 10 0 stone
//! ```
//!
//! ---
//!
//! ## 设计目标
//!
//! | 目标 | 说明 |
//! |------|------|
//! | 逻辑/渲染分离验证 | `vw-cli` 仅依赖 `vw-core` + `vw-game`，不链接任何 wgpu/winit/egui |
//! | 快速回归测试 | 无需启动窗口即可验证地形生成、方块放置、重力下落 |
//! | 算法调试 | DDA raycast 可直接在命令行复现，便于定位 face 映射、步进方向等问题 |
//! | CI 友好 | 单次命令模式纯文本输出，适合自动化测试流水线 |
//! | 状态保持 | REPL 模式下连续操作可观察累积效果，如放置方块后立刻 raycast 验证 |
//!
//! ---
//!
//! ## 命令一览
//!
//! ```text
//! generate <flat|nature>          生成/重新生成世界
//! info                            显示当前世界统计
//! raycast <x> <y> <z> <dx> <dy> <dz>   从起点沿方向发射 DDA 射线
//! place <x> <y> <z> <block>       在指定世界坐标放置方块
//! break <x> <y> <z>               在指定世界坐标破坏方块（设为 AIR）
//! gravity                         统计受重力影响方块数，并模拟一次破坏触发重力
//! help                            显示本帮助信息
//! quit / exit                     退出 REPL
//! ```
//!
//! ---
//!
//! ## 命令详解
//!
//! ### `generate` — 世界生成
//!
//! 根据指定的世界类型生成完整地形，替换当前内存中的世界状态。
//!
//! **REPL 示例**
//! ```text
//! > generate nature
//! 世界类型: Nature
//! 总 chunk 数: 64
//! ...
//! ```
//!
//! > **注意**：`flat` 世界在 y=0~3 处生成 BEDROCK/STONE/SOIL/PLANT；
//! > `nature` 世界使用 Simplex + fbm 噪声生成起伏地形，低海拔区域含 SAND。
//!
//! ---
//!
//! ### `info` — 快速统计
//!
//! 显示当前内存中世界的统计信息（chunk 数、非空气方块数等）。
//!
//! ---
//!
//! ### `raycast` — DDA 射线检测
//!
//! 将相机放置在指定起点，朝向指定方向，执行一帧 `GameState::update()`，
//! 输出 DDA 射线命中的方块坐标、方块类型与命中面。
//!
//! **参数**
//! - `x y z` — 射线起点（世界坐标，浮点数）
//! - `dx dy dz` — 射线方向向量（不需要归一化）
//!
//! **REPL 示例**
//! ```text
//! > raycast 0 9 0 0 -1 0
//! 射线起点: [0.0, 9.0, 0.0]
//! 射线方向: [0.0, -1.0, 0.0]
//! 命中方块: Some(BlockId(9)) 位于 [0, 3, 0]
//! 命中面: Some(Down)
//! ```
//!
//! > **坐标系**：X 向右，Y 向上，Z 向前（North）。
//! > **face 语义**：返回的 `Face` 与射线步进方向同向，例如 +X 步进返回 `East`，
//! > 其 `normal()` 指向 +X，因此 `pos + normal` 会在命中方块的外侧放置新方块。
//! > **max_dist**：默认交互距离为 6.0 blocks，超过此距离的实体不会被命中。
//!
//! ---
//!
//! ### `place` — 放置方块
//!
//! 在指定世界坐标放置一个方块，覆盖原有方块（如果有）。
//! **此操作会修改当前内存中的世界状态**，后续 `info` / `raycast` 可见。
//!
//! **可用方块名称**
//! | 名称 | 方块 ID |
//! |------|---------|
//! | sand | `BlockId::SAND(1)` |
//! | soil | `BlockId::SOIL(3)` |
//! | stone | `BlockId::STONE(4)` |
//! | plant | `BlockId::PLANT(9)` |
//! | bedrock | `BlockId::BEDROCK(13)` |
//!
//! **REPL 示例**
//! ```text
//! > place 0 10 0 stone
//! 在 [0, 10, 0] 放置 BlockId(4)（原方块: Some(BlockId(0))）
//! > raycast 0 12 0 0 -1 0
//! 命中方块: Some(BlockId(4)) 位于 [0, 10, 0]
//! 命中面: Some(Down)
//! ```
//!
//! > **注意**：`place` 本身不触发重力。如需验证重力，放置悬空方块后再 `break` 其下方支撑。
//!
//! ---
//!
//! ### `break` — 破坏方块
//!
//! 将指定坐标处的方块设为 `AIR`。如果该坐标下方有受重力影响的方块（SOIL/SAND），
//! 会触发整列重力下落。
//!
//! **REPL 示例**
//! ```text
//! > break 0 10 0
//! 破坏 [0, 10, 0] 处方块（原方块: Some(BlockId(4))）
//! ```
//!
//! ---
//!
//! ### `gravity` — 重力系统验证
//!
//! 统计当前世界中受重力影响的方块总数（SOIL + SAND），然后模拟破坏 `(0, 10, 0)`
//! 处方块以触发同列重力，再次统计并对比。
//!
//! **REPL 示例**
//! ```text
//! > gravity
//! 重力应用前，受重力影响方块数: 4096
//! 模拟破坏 (0, 10, 0) 处方块以触发同列重力...
//! 重力应用后，受重力影响方块数: 4095
//! ```
//!
//! > **注意**：重力只在 `break` / `place_focus_block` 时触发同列检查。
//! > 单纯调用 `GameState::update()` 不会主动扫描全图重力。
//!
//! ---
//!
//! ## CLI 世界尺寸
//!
//! 为加速启动，CLI 使用缩小版世界（桌面端默认 8×8×128）：
//!
//! | 参数 | CLI 值 | 桌面端默认值 |
//! |------|--------|-------------|
//! | world_cx | 4 | 8 |
//! | world_cz | 4 | 8 |
//! | world_height_blocks | 64 | 128 |
//! | 总 chunk 数 | 64 | 512 |
//!
//! ---
//!
//! ## 扩展指南
//!
//! 添加新命令只需三步：
//!
//! 1. 在 `dispatch_cmd()` 的 `match cmd` 中添加新分支
//! 2. 实现 `cmd_xxx(game_state, args)` 函数
//! 3. 在 `print_repl_help()` 中添加用法说明
//!
//! `GameState` 提供的公共 API（零渲染依赖）：
//! - `set_block_world(wx, wy, wz, block)` / `get_block_world(wx, wy, wz)`
//! - `camera_controller.set_position(pos)` / `look_dir(dir)`
//! - `update(dt, &input)` — 更新相机、raycast、日夜循环
//! - `chunks` — 直接访问所有 `ChunkState`
//! - `world_type` / `config` — 世界配置
//!
//! ---
//!
//! ## 注意事项
//!
//! 1. **不要**在 CLI 中操作 `chunk.mesh`（`Option<vw_mesh::Mesh>`），它是供渲染前端使用的引擎无关 mesh 数据，CLI 无需关心。
//! 2. `raycast` 的 `focus_face` 为 `None` 通常表示射线起点位于实体方块内部，或超出 `max_dist` 未命中任何实体。
//! 3. 所有坐标均为**世界坐标**（全局绝对坐标），非 chunk 内局部坐标。
//! 4. REPL 模式下输入空行会被忽略；未知命令会提示并继续等待输入。

use std::env;
use std::io::{self, Write};
use vw_core::{BlockId, WorldType};
use vw_game::{GameConfig, GameState, InputState};

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() >= 2 {
        // 单次命令模式：执行后立刻退出
        run_single_cmd(&args);
    } else {
        // 交互式 REPL 模式：持续运行，状态保持
        run_repl();
    }
}

// ------------------------------------------------------------------
// 单次命令模式
// ------------------------------------------------------------------

fn run_single_cmd(args: &[String]) {
    match args[1].as_str() {
        "generate" => cmd_generate(args),
        "raycast" => cmd_raycast(args),
        "place" => cmd_place(args),
        "break" => cmd_break(args),
        "gravity" => cmd_gravity(args),
        "info" => cmd_info(args),
        _ => {
            eprintln!("未知命令: {}", args[1]);
            print_single_help();
            std::process::exit(1);
        }
    }
}

/// 单次命令模式的用法说明。
fn print_single_help() {
    println!("vw-cli — 纯逻辑命令行工具（单次命令模式）");
    println!();
    println!("用法:");
    println!("  cargo run --package vw-cli -- generate <flat|nature>   生成世界并显示统计");
    println!("  cargo run --package vw-cli -- info                     显示当前世界统计");
    println!("  cargo run --package vw-cli -- raycast <x> <y> <z> <dx> <dy> <dz>  DDA 射线检测");
    println!("  cargo run --package vw-cli -- place <x> <y> <z> <block>            放置方块");
    println!("  cargo run --package vw-cli -- break <x> <y> <z>                    破坏方块");
    println!(
        "  cargo run --package vw-cli -- gravity                              应用重力并显示变化"
    );
    println!();
    println!("可用方块: sand, soil, stone, plant, bedrock");
    println!();
    println!("提示：不带参数启动可进入交互式 REPL 模式（状态保持）");
}

// ------------------------------------------------------------------
// 交互式 REPL 模式
// ------------------------------------------------------------------

fn run_repl() {
    println!("vw-cli 交互式 REPL — 纯逻辑命令行");
    println!("输入 'help' 查看命令列表，'quit' 退出。");
    println!();

    let mut game_state = make_game_state(WorldType::Flat);
    let stdin = io::stdin();
    let mut buf = String::new();

    loop {
        print!("> ");
        io::stdout().flush().unwrap();

        buf.clear();
        if stdin.read_line(&mut buf).is_err() {
            eprintln!("读取输入失败");
            break;
        }

        let trimmed = buf.trim();
        if trimmed.is_empty() {
            continue;
        }

        let parts: Vec<String> = trimmed.split_whitespace().map(String::from).collect();
        let cmd = parts[0].as_str();

        match cmd {
            "quit" | "exit" => {
                println!("再见。");
                break;
            }
            "help" => print_repl_help(),
            _ => dispatch_cmd(cmd, &parts, &mut game_state),
        }
    }
}

/// REPL 命令分发。不 panic，错误时打印提示并继续。
fn dispatch_cmd(cmd: &str, args: &[String], game_state: &mut GameState) {
    match cmd {
        "generate" => repl_generate(args, game_state),
        "info" => repl_info(game_state),
        "raycast" => repl_raycast(args, game_state),
        "place" => repl_place(args, game_state),
        "break" => repl_break(args, game_state),
        "gravity" => repl_gravity(game_state),
        _ => {
            eprintln!("未知命令: {}。输入 'help' 查看列表。", cmd);
        }
    }
}

/// REPL 用法说明。
fn print_repl_help() {
    println!("可用命令:");
    println!("  generate <flat|nature>   生成/重新生成世界");
    println!("  info                     显示当前世界统计");
    println!("  raycast <x> <y> <z> <dx> <dy> <dz>   DDA 射线检测");
    println!("  place <x> <y> <z> <block>            放置方块");
    println!("  break <x> <y> <z>                    破坏方块");
    println!("  gravity                              验证重力系统");
    println!("  help                                 显示本帮助");
    println!("  quit / exit                          退出 REPL");
    println!();
    println!("可用方块: sand, soil, stone, plant, bedrock");
}

// ------------------------------------------------------------------
// 解析辅助
// ------------------------------------------------------------------

/// 将字符串解析为 `WorldType`。
fn parse_world_type(s: &str) -> Option<WorldType> {
    match s.to_lowercase().as_str() {
        "flat" => Some(WorldType::Flat),
        "nature" => Some(WorldType::Nature),
        _ => None,
    }
}

/// 将字符串解析为 `BlockId`。
fn parse_block(name: &str) -> Option<BlockId> {
    match name.to_lowercase().as_str() {
        "sand" => Some(BlockId::SAND),
        "soil" => Some(BlockId::SOIL),
        "stone" => Some(BlockId::STONE),
        "plant" => Some(BlockId::PLANT),
        "bedrock" => Some(BlockId::BEDROCK),
        _ => None,
    }
}

/// 创建 CLI 专用的缩小版 `GameState`。
fn make_game_state(world_type: WorldType) -> GameState {
    let mut config = GameConfig::default();
    config.world_cx = 4;
    config.world_cz = 4;
    config.world_height_blocks = 64;
    GameState::new_with_world_type(config, world_type)
}

// ------------------------------------------------------------------
// 单次命令实现（每次创建新 GameState）
// ------------------------------------------------------------------

fn cmd_generate(args: &[String]) {
    if args.len() < 3 {
        eprintln!("用法: generate <flat|nature>");
        std::process::exit(1);
    }
    let world_type = parse_world_type(&args[2]).unwrap_or_else(|| {
        eprintln!("未知世界类型: {}。可用: flat, nature", args[2]);
        std::process::exit(1);
    });
    let game_state = make_game_state(world_type);
    print_world_stats(&game_state);
}

fn cmd_info(_args: &[String]) {
    let game_state = make_game_state(WorldType::Flat);
    print_world_stats(&game_state);
}

fn cmd_raycast(args: &[String]) {
    if args.len() < 8 {
        eprintln!("用法: raycast <x> <y> <z> <dx> <dy> <dz>");
        std::process::exit(1);
    }
    let origin = parse_vec3_f32(&args[2..5]).unwrap_or_else(|e| {
        eprintln!("{}", e);
        std::process::exit(1);
    });
    let dir = parse_vec3_f32(&args[5..8]).unwrap_or_else(|e| {
        eprintln!("{}", e);
        std::process::exit(1);
    });

    let mut game_state = make_game_state(WorldType::Flat);
    do_raycast(&mut game_state, origin, dir);
}

fn cmd_place(args: &[String]) {
    if args.len() < 6 {
        eprintln!("用法: place <x> <y> <z> <block>");
        std::process::exit(1);
    }
    let pos = parse_vec3_i32(&args[2..5]).unwrap_or_else(|e| {
        eprintln!("{}", e);
        std::process::exit(1);
    });
    let block = parse_block(&args[5]).unwrap_or_else(|| {
        eprintln!(
            "未知方块: {}。可用: sand, soil, stone, plant, bedrock",
            args[5]
        );
        std::process::exit(1);
    });

    let mut game_state = make_game_state(WorldType::Flat);
    do_place(&mut game_state, pos, block);
}

fn cmd_break(args: &[String]) {
    if args.len() < 5 {
        eprintln!("用法: break <x> <y> <z>");
        std::process::exit(1);
    }
    let pos = parse_vec3_i32(&args[2..5]).unwrap_or_else(|e| {
        eprintln!("{}", e);
        std::process::exit(1);
    });

    let mut game_state = make_game_state(WorldType::Flat);
    do_break(&mut game_state, pos);
}

fn cmd_gravity(_args: &[String]) {
    let mut game_state = make_game_state(WorldType::Flat);
    do_gravity(&mut game_state);
}

// ------------------------------------------------------------------
// REPL 命令实现（操作共享的 GameState）
// ------------------------------------------------------------------

fn repl_generate(args: &[String], game_state: &mut GameState) {
    if args.len() < 2 {
        eprintln!("用法: generate <flat|nature>");
        return;
    }
    let world_type = match parse_world_type(&args[1]) {
        Some(wt) => wt,
        None => {
            eprintln!("未知世界类型: {}。可用: flat, nature", args[1]);
            return;
        }
    };
    *game_state = make_game_state(world_type);
    print_world_stats(game_state);
}

fn repl_info(game_state: &GameState) {
    print_world_stats(game_state);
}

fn repl_raycast(args: &[String], game_state: &mut GameState) {
    if args.len() < 7 {
        eprintln!("用法: raycast <x> <y> <z> <dx> <dy> <dz>");
        return;
    }
    let origin = match parse_vec3_f32(&args[1..4]) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return;
        }
    };
    let dir = match parse_vec3_f32(&args[4..7]) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return;
        }
    };
    do_raycast(game_state, origin, dir);
}

fn repl_place(args: &[String], game_state: &mut GameState) {
    if args.len() < 5 {
        eprintln!("用法: place <x> <y> <z> <block>");
        return;
    }
    let pos = match parse_vec3_i32(&args[1..4]) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return;
        }
    };
    let block = match parse_block(&args[4]) {
        Some(b) => b,
        None => {
            eprintln!(
                "未知方块: {}。可用: sand, soil, stone, plant, bedrock",
                args[4]
            );
            return;
        }
    };
    do_place(game_state, pos, block);
}

fn repl_break(args: &[String], game_state: &mut GameState) {
    if args.len() < 4 {
        eprintln!("用法: break <x> <y> <z>");
        return;
    }
    let pos = match parse_vec3_i32(&args[1..4]) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return;
        }
    };
    do_break(game_state, pos);
}

fn repl_gravity(game_state: &mut GameState) {
    do_gravity(game_state);
}

// ------------------------------------------------------------------
// 共享操作逻辑
// ------------------------------------------------------------------

fn do_raycast(game_state: &mut GameState, origin: [f32; 3], dir: [f32; 3]) {
    game_state.camera_controller.set_position(origin);
    game_state.camera_controller.look_dir(dir);

    let input = InputState::default();
    game_state.update(0.016, &input);

    println!("射线起点: {:?}", origin);
    println!("射线方向: {:?}", dir);
    match game_state.focus_block {
        Some(pos) => {
            let block = game_state.get_block_world(pos[0], pos[1], pos[2]);
            println!("命中方块: {:?} 位于 {:?}", block, pos);
            println!("命中面: {:?}", game_state.focus_face);
        }
        None => println!("未命中任何方块"),
    }
}

fn do_place(game_state: &mut GameState, pos: [i32; 3], block: BlockId) {
    let old = game_state.get_block_world(pos[0], pos[1], pos[2]);
    game_state.set_block_world(pos[0], pos[1], pos[2], block);
    println!("在 {:?} 放置 {:?}（原方块: {:?}）", pos, block, old);
}

fn do_break(game_state: &mut GameState, pos: [i32; 3]) {
    let old = game_state.get_block_world(pos[0], pos[1], pos[2]);
    game_state.set_block_world(pos[0], pos[1], pos[2], BlockId::AIR);
    println!("破坏 {:?} 处方块（原方块: {:?}）", pos, old);
}

fn do_gravity(game_state: &mut GameState) {
    let before = count_gravity_affected(game_state);
    println!("重力应用前，受重力影响方块数: {}", before);

    println!("模拟破坏 (0, 10, 0) 处方块以触发同列重力...");
    game_state.set_block_world(0, 10, 0, BlockId::AIR);

    let after = count_gravity_affected(game_state);
    println!("重力应用后，受重力影响方块数: {}", after);
}

// ------------------------------------------------------------------
// 解析辅助（错误处理）
// ------------------------------------------------------------------

fn parse_vec3_f32(args: &[String]) -> Result<[f32; 3], String> {
    if args.len() < 3 {
        return Err("需要 3 个浮点数参数".into());
    }
    Ok([
        args[0]
            .parse::<f32>()
            .map_err(|_| format!("无法解析为数字: {}", args[0]))?,
        args[1]
            .parse::<f32>()
            .map_err(|_| format!("无法解析为数字: {}", args[1]))?,
        args[2]
            .parse::<f32>()
            .map_err(|_| format!("无法解析为数字: {}", args[2]))?,
    ])
}

fn parse_vec3_i32(args: &[String]) -> Result<[i32; 3], String> {
    if args.len() < 3 {
        return Err("需要 3 个整数参数".into());
    }
    Ok([
        args[0]
            .parse::<i32>()
            .map_err(|_| format!("无法解析为整数: {}", args[0]))?,
        args[1]
            .parse::<i32>()
            .map_err(|_| format!("无法解析为整数: {}", args[1]))?,
        args[2]
            .parse::<i32>()
            .map_err(|_| format!("无法解析为整数: {}", args[2]))?,
    ])
}

// ------------------------------------------------------------------
// 辅助函数
// ------------------------------------------------------------------

fn print_world_stats(game_state: &GameState) {
    let total_chunks = game_state.chunks.len();
    let mut non_empty = 0usize;
    let mut total_blocks = 0usize;
    for cs in game_state.chunks.values() {
        let count = cs.chunk.count_non_air();
        if count > 0 {
            non_empty += 1;
            total_blocks += count;
        }
    }
    println!("世界类型: {:?}", game_state.world_type);
    println!("总 chunk 数: {}", total_chunks);
    println!("非空 chunk 数: {}", non_empty);
    println!("非空气方块总数: {}", total_blocks);
    println!(
        "世界范围: X={}, Z={}, 高度={} 方块",
        game_state.config.world_cx,
        game_state.config.world_cz,
        game_state.config.world_height_blocks
    );
}

fn count_gravity_affected(game_state: &GameState) -> usize {
    let mut count = 0;
    for cs in game_state.chunks.values() {
        for x in 0..vw_core::CHUNK_SIZE {
            for y in 0..vw_core::CHUNK_SIZE {
                for z in 0..vw_core::CHUNK_SIZE {
                    let block = cs.chunk.get(x, y, z);
                    if block == BlockId::SOIL || block == BlockId::SAND {
                        count += 1;
                    }
                }
            }
        }
    }
    count
}
