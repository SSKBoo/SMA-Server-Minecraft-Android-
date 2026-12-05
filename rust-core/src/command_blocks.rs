use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

pub const MAX_CMD_BLOCK_EXECS_PER_TICK: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandBlockMode {
    Impulse,
    Chain,
    Repeat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandBlockFacing {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl CommandBlockFacing {
    pub fn step(self) -> (i32, i32, i32) {
        match self {
            Self::Down => (0, -1, 0),
            Self::Up => (0, 1, 0),
            Self::North => (0, 0, -1),
            Self::South => (0, 0, 1),
            Self::West => (-1, 0, 0),
            Self::East => (1, 0, 0),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommandBlock {
    pub pos: (i32, i32, i32),
    pub mode: CommandBlockMode,
    pub facing: CommandBlockFacing,
    pub conditional: bool,
    pub command: String,
    pub powered: bool,
    pub auto: bool,
    pub last_success: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CommandBlockWorld {
    pub blocks: HashMap<(i32, i32, i32), CommandBlock>,
}

impl CommandBlockWorld {
    pub fn place(&mut self, block: CommandBlock) {
        self.blocks.insert(block.pos, block);
    }

    pub fn remove(&mut self, pos: (i32, i32, i32)) -> bool {
        self.blocks.remove(&pos).is_some()
    }

    pub fn set_redstone_power<F>(
        &mut self,
        pos: (i32, i32, i32),
        power_on: bool,
        dispatch: &mut F,
    ) -> usize
    where
        F: FnMut(&str) -> bool,
    {
        let mut execs = 0usize;
        let rising = if let Some(b) = self.blocks.get_mut(&pos) {
            let r = power_on && !b.powered;
            b.powered = power_on;
            r && b.mode == CommandBlockMode::Impulse
        } else {
            false
        };
        if rising {
            self.run_chain_from(pos, dispatch, &mut execs);
        }
        execs
    }

    pub fn tick<F>(&mut self, dispatch: &mut F) -> usize
    where
        F: FnMut(&str) -> bool,
    {
        let mut execs = 0usize;
        let repeat_starts: Vec<(i32, i32, i32)> = self
            .blocks
            .values()
            .filter(|b| b.mode == CommandBlockMode::Repeat && (b.powered || b.auto))
            .map(|b| b.pos)
            .collect();
        for start in repeat_starts {
            if execs >= MAX_CMD_BLOCK_EXECS_PER_TICK {
                break;
            }
            self.run_chain_from(start, dispatch, &mut execs);
        }
        execs
    }

    fn run_chain_from<F>(&mut self, start: (i32, i32, i32), dispatch: &mut F, execs: &mut usize)
    where
        F: FnMut(&str) -> bool,
    {
        let mut cur = start;
        let mut prev_success = true;
        let mut visited = std::collections::HashSet::new();
        while *execs < MAX_CMD_BLOCK_EXECS_PER_TICK && visited.insert(cur) {
            let Some(blk) = self.blocks.get(&cur).cloned() else {
                break;
            };
            if cur != start && blk.mode != CommandBlockMode::Chain {
                break;
            }
            if blk.conditional && !prev_success {
                if let Some(m) = self.blocks.get_mut(&cur) {
                    m.last_success = false;
                }
                prev_success = false;
                *execs += 1;
            } else {
                let ok = if blk.command.trim().is_empty() {
                    false
                } else {
                    dispatch(&blk.command)
                };
                if let Some(m) = self.blocks.get_mut(&cur) {
                    m.last_success = ok;
                }
                prev_success = ok;
                *execs += 1;
            }
            let (dx, dy, dz) = blk.facing.step();
            let (Some(nx), Some(ny), Some(nz)) = (
                cur.0.checked_add(dx),
                cur.1.checked_add(dy),
                cur.2.checked_add(dz),
            ) else {
                break;
            };
            cur = (nx, ny, nz);
        }
    }

    pub fn save_to_world_dir(&self, world_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(world_dir)?;
        let list: Vec<&CommandBlock> = self.blocks.values().collect();
        let json = serde_json::to_vec(&list).map_err(std::io::Error::other)?;
        let path = world_dir.join("command_blocks.json");
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, &json)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn load_from_world_dir(&mut self, world_dir: &Path) -> usize {
        let path = world_dir.join("command_blocks.json");
        let Ok(bytes) = std::fs::read(path) else {
            return 0;
        };
        let Ok(list) = serde_json::from_slice::<Vec<CommandBlock>>(&bytes) else {
            return 0;
        };
        self.blocks.clear();
        for b in list {
            self.blocks.insert(b.pos, b);
        }
        self.blocks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_blocks_impulse_chain_repeat_and_tick_cap_work() {
        let mut cw = CommandBlockWorld::default();
        cw.place(CommandBlock {
            pos: (0, 64, 0),
            mode: CommandBlockMode::Impulse,
            facing: CommandBlockFacing::East,
            conditional: false,
            command: "/say uno".into(),
            powered: false,
            auto: false,
            last_success: false,
        });
        cw.place(CommandBlock {
            pos: (1, 64, 0),
            mode: CommandBlockMode::Chain,
            facing: CommandBlockFacing::East,
            conditional: true,
            command: "/say dos".into(),
            powered: true,
            auto: true,
            last_success: false,
        });

        let mut ran = Vec::new();
        let count = cw.set_redstone_power((0, 64, 0), true, &mut |cmd| {
            ran.push(cmd.to_string());
            true
        });
        assert_eq!(count, 2);
        assert_eq!(ran, vec!["/say uno", "/say dos"]);

        // Bucle Repeat + Chain acotado por MAX_CMD_BLOCK_EXECS_PER_TICK = 64
        let mut loop_cw = CommandBlockWorld::default();
        loop_cw.place(CommandBlock {
            pos: (0, 64, 0),
            mode: CommandBlockMode::Repeat,
            facing: CommandBlockFacing::East,
            conditional: false,
            command: "/say r".into(),
            powered: true,
            auto: true,
            last_success: false,
        });
        for i in 1..=80 {
            loop_cw.place(CommandBlock {
                pos: (i, 64, 0),
                mode: CommandBlockMode::Chain,
                facing: CommandBlockFacing::East,
                conditional: false,
                command: "/say c".into(),
                powered: true,
                auto: true,
                last_success: false,
            });
        }
        let execs = loop_cw.tick(&mut |_| true);
        assert_eq!(execs, MAX_CMD_BLOCK_EXECS_PER_TICK);
    }

    #[test]
    fn command_block_conditional_cycle_terminates_without_infinite_loop() {
        let mut cw = CommandBlockWorld::default();
        // Ciclo de 2 bloques Chain condicionales apuntándose mutuamente
        cw.place(CommandBlock {
            pos: (0, 64, 0),
            mode: CommandBlockMode::Impulse,
            facing: CommandBlockFacing::East,
            conditional: true,
            command: "/say a".into(),
            powered: false,
            auto: false,
            last_success: false,
        });
        cw.place(CommandBlock {
            pos: (1, 64, 0),
            mode: CommandBlockMode::Chain,
            facing: CommandBlockFacing::West,
            conditional: true,
            command: "/say b".into(),
            powered: true,
            auto: true,
            last_success: false,
        });
        let execs = cw.set_redstone_power((0, 64, 0), true, &mut |_| false);
        assert_eq!(execs, 2);
    }
}
