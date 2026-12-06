//! FTB Ultimine for Horizon: chain mining.
//!
//! Break one block and every block of the same kind connected to it comes down
//! with it, up to a limit. Each member breaks as the player's own break, so its
//! drops, enchantments, tool wear, statistics and exhaustion are the game's, not
//! a shortcut's.
//!
//! Where the original intercepts the player's break and harvests the vein, this
//! port hears `break_block` for the first block, walks the vein from it, and
//! breaks each member through `PlayerRef::destroy_block`. That call re-enters
//! `break_block` for every block it destroys, so the mod keeps a per-player
//! guard and lets its own breaks pass. The walk runs on the next server tick,
//! not inside the hook: the engine refuses a break started from inside eight
//! others, and a hook that breaks is one of them.
//!
//! Settings are a `Server` config file (`serverconfig/ultimine-server.toml`,
//! otherwise `config/ultimine-server.toml`). `SettingSpec` values are client
//! settings: the typed reads live on `ClientHost`, and a `side = "server"` mod
//! has no Options > Mods page, so a config file is the server-side equivalent.
//! The game writes the default file when missing and reloads edits on tick.
use mod_api::{
    BlockKey, BreakBlockEvent, Config, ConfigKind, ConfigLoadingEvent, ConfigReloadingEvent, Flow,
    Hooks, HostSide, LevelRef, PlayerRef, Registrar, RegistrationContext, RegisterConfigsEvent,
    ServerHost, ServerTickEvent, ServerTickPhase,
};
use std::collections::HashSet;
use std::sync::Mutex;

/// 已知矿石标签。标签无法反向枚举，只能列举；未知标签由 API 返回 false。
const KNOWN_TAGS: [&str; 5] = [
    "minecraft:ores",
    "c:ores",
    "forge:ores",
    "twilightforest:ores",
    "twilightforest:gem_ores",
];

/// 默认配置文本，写入缺失的配置文件。
const DEFAULT_CONFIG: &str = "\
# FTB Ultimine (Horizon)
# 连锁上限（含玩家亲自破坏的第一块）：32 / 64 / 128 / 256
limit = 64
# sphere 与 column 形状的半径；vein 形状忽略此项
radius = 3
# 形状：vein（连通块）、sphere（球）、column（竖直柱）
shape = \"vein\"
# 为 true 时，同属一个已知矿石标签的方块也视为同种
tag_mode = false
# 触发方式：sneak（蹲下）、always（无需蹲下）
trigger = \"sneak\"
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Vein,
    Sphere,
    Column,
}

impl Shape {
    fn from_str(value: &str) -> Self {
        match value {
            "sphere" => Self::Sphere,
            "column" => Self::Column,
            _ => Self::Vein,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trigger {
    Sneak,
    Always,
}

impl Trigger {
    fn from_str(value: &str) -> Self {
        match value {
            "always" => Self::Always,
            _ => Self::Sneak,
        }
    }
}

#[derive(Clone, Copy)]
struct Settings {
    limit: usize,
    radius: i32,
    shape: Shape,
    tag_mode: bool,
    trigger: Trigger,
}

impl Settings {
    const DEFAULT: Self = Self {
        limit: 64,
        radius: 3,
        shape: Shape::Vein,
        tag_mode: false,
        trigger: Trigger::Sneak,
    };

    fn from_toml(text: &str) -> Self {
        let mut settings = Self::DEFAULT;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value
                .split('#')
                .next()
                .unwrap_or_default()
                .trim()
                .trim_matches('"')
                .trim_matches('\'');
            match key.trim() {
                "limit" => {
                    if let Ok(n) = value.parse::<usize>() {
                        settings.limit = [32, 64, 128, 256]
                            .into_iter()
                            .find(|allowed| *allowed == n)
                            .unwrap_or(64);
                    }
                }
                "radius" => {
                    if let Ok(n) = value.parse::<i32>() {
                        settings.radius = n.clamp(1, 16);
                    }
                }
                "shape" => settings.shape = Shape::from_str(value),
                "tag_mode" => {
                    settings.tag_mode = matches!(value, "true" | "yes" | "1" | "on");
                }
                "trigger" => settings.trigger = Trigger::from_str(value),
                _ => {}
            }
        }
        settings
    }
}

/// 六个面邻居，BFS 访问顺序。
const NEIGHBOURS: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

/// 一次破坏待到下一 tick 连成的链。
struct Pending {
    player: PlayerRef,
    origin: [i32; 3],
    block: BlockKey,
}

#[derive(Default)]
pub struct Ultimine {
    /// 从玩家听到的破坏，留到下一 server tick 连锁。
    queue: Mutex<Vec<Pending>>,
}

/// 当前世界的配置。`ConfigKind::Server` 每个世界加载一次，修改文件后热重载。
static SETTINGS: Mutex<Settings> = Mutex::new(Settings::DEFAULT);

/// 正在连锁的玩家 uuid：它们发起的破坏不应再触发新的连锁。
static CHAINING: Mutex<Vec<u128>> = Mutex::new(Vec::new());

#[mod_api::horizon_mod]
impl Hooks for Ultimine {
    fn register(&self, _: &mut dyn Registrar, _: &RegistrationContext) {}

    /// 声明本 mod 的服务端配置文件。游戏在文件缺失时写入 `DEFAULT_CONFIG`，
    /// 每个世界打开前读取一次，并在文件变化时调用 `config_reloading`。
    fn register_configs(&self, _: HostSide, event: &mut RegisterConfigsEvent<'_>) {
        event.configs.push(Config::new(
            "ultimine",
            ConfigKind::Server,
            DEFAULT_CONFIG,
        ));
    }

    fn config_loading(&self, _: HostSide, event: &mut ConfigLoadingEvent<'_>) {
        if event.config.mod_id == "ultimine" {
            *SETTINGS.lock().unwrap() = Settings::from_toml(&event.config.text);
        }
    }

    fn config_reloading(&self, _: HostSide, event: &mut ConfigReloadingEvent<'_>) {
        if event.config.mod_id == "ultimine" {
            *SETTINGS.lock().unwrap() = Settings::from_toml(&event.config.text);
        }
    }

    /// 玩家破坏方块：把它的连锁排到下一 tick。取消从来不是本 mod 的职责，
    /// 所以第一块总是照常掉落。
    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        let Some(player) = host.players().acting_player() else {
            return Flow::Continue;
        };
        // 本 mod 自己发起的破坏也会到这里，不能再连锁一次。
        if CHAINING.lock().unwrap().contains(&player.uuid()) {
            return Flow::Continue;
        }
        let settings = *SETTINGS.lock().unwrap();
        // 默认需要蹲下；`always` 由服务端配置放开，按键读取只在客户端可用，
        // 因此无法提供“蹲下+Alt”等自定义按键触发。
        if settings.trigger == Trigger::Sneak
            && player.is_secondary_use_active(host) != Some(true)
        {
            return Flow::Continue;
        }
        self.queue.lock().unwrap().push(Pending {
            player,
            origin: event.pos,
            block: event.state.block(),
        });
        Flow::Continue
    }

    /// 执行排队中的连锁，一次一个，不在任何 hook 内部。
    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent) {
        // 每 tick 只走一遍：hook 在 tick 首尾都会触发。
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            return;
        }
        let batch: Vec<Pending> = self.queue.lock().unwrap().drain(..).collect();
        for pending in batch {
            Self::chain(host, &pending);
        }
    }
}

impl Ultimine {
    /// 从 `pending.origin` 收集连锁成员，逐个作为玩家自己的破坏执行。
    fn chain(host: &mut dyn ServerHost, pending: &Pending) {
        let Some(level) = pending.player.level(host) else {
            return;
        };
        let settings = *SETTINGS.lock().unwrap();
        // `destroy_block` 会听到 `break_block`，整段都要挡住递归。
        CHAINING.lock().unwrap().push(pending.player.uuid());
        let members = match settings.shape {
            Shape::Vein => Self::vein(host, level, pending, settings),
            Shape::Sphere => Self::sphere(host, level, pending, settings),
            Shape::Column => Self::column(host, level, pending, settings),
        };
        for pos in members {
            pending.player.destroy_block(host, pos, false);
        }
        let mut chaining = CHAINING.lock().unwrap();
        if let Some(index) = chaining
            .iter()
            .position(|uuid| *uuid == pending.player.uuid())
        {
            chaining.remove(index);
        }
    }

    /// 起点所在的标签集合；标签未知时 API 返回 false，逐标签缓存避免重复查询。
    fn origin_tags(host: &dyn ServerHost, block: BlockKey, tag_mode: bool) -> Vec<&'static str> {
        if !tag_mode {
            return Vec::new();
        }
        KNOWN_TAGS
            .iter()
            .copied()
            .filter(|tag| host.block_in_tag(block, tag) == Some(true))
            .collect()
    }

    fn matches(host: &dyn ServerHost, block: BlockKey, origin: BlockKey, tags: &[&str]) -> bool {
        block == origin
            || tags
                .iter()
                .any(|tag| host.block_in_tag(block, tag) == Some(true))
    }

    /// 连通块：从起点做 BFS，收集同种方块。起点由玩家自己的破坏处理，不在结果里。
    fn vein(
        host: &dyn ServerHost,
        level: LevelRef,
        pending: &Pending,
        settings: Settings,
    ) -> Vec<[i32; 3]> {
        let tags = Self::origin_tags(host, pending.block, settings.tag_mode);
        let mut seen = HashSet::new();
        let mut frontier = vec![pending.origin];
        seen.insert(pending.origin);
        let mut found = Vec::new();
        while let Some(at) = frontier.pop() {
            if found.len() + 1 >= settings.limit {
                break;
            }
            for offset in NEIGHBOURS {
                let next = [at[0] + offset[0], at[1] + offset[1], at[2] + offset[2]];
                if !seen.insert(next) {
                    continue;
                }
                if level
                    .block_state(host, next)
                    .is_some_and(|state| Self::matches(host, state.block(), pending.block, &tags))
                {
                    found.push(next);
                    frontier.push(next);
                }
            }
        }
        found
    }

    /// 球体：以起点为中心、半径 R 内的所有方块，按距离平方枚举。
    fn sphere(
        host: &dyn ServerHost,
        level: LevelRef,
        pending: &Pending,
        settings: Settings,
    ) -> Vec<[i32; 3]> {
        let tags = Self::origin_tags(host, pending.block, settings.tag_mode);
        let radius = settings.radius;
        let radius_sq = radius * radius;
        let mut found = Vec::new();
        for dx in -radius..=radius {
            for dy in -radius..=radius {
                for dz in -radius..=radius {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    if dx * dx + dy * dy + dz * dz > radius_sq {
                        continue;
                    }
                    let at = [
                        pending.origin[0] + dx,
                        pending.origin[1] + dy,
                        pending.origin[2] + dz,
                    ];
                    if found.len() + 1 >= settings.limit {
                        return found;
                    }
                    if level
                        .block_state(host, at)
                        .is_some_and(|state| Self::matches(host, state.block(), pending.block, &tags))
                    {
                        found.push(at);
                    }
                }
            }
        }
        found
    }

    /// 柱状：起点上下各 R 格，不含起点。
    fn column(
        host: &dyn ServerHost,
        level: LevelRef,
        pending: &Pending,
        settings: Settings,
    ) -> Vec<[i32; 3]> {
        let tags = Self::origin_tags(host, pending.block, settings.tag_mode);
        let mut found = Vec::new();
        for dy in -settings.radius..=settings.radius {
            if dy == 0 {
                continue;
            }
            if found.len() + 1 >= settings.limit {
                break;
            }
            let at = [pending.origin[0], pending.origin[1] + dy, pending.origin[2]];
            if level
                .block_state(host, at)
                .is_some_and(|state| Self::matches(host, state.block(), pending.block, &tags))
            {
                found.push(at);
            }
        }
        found
    }
}
