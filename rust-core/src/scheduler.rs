use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ScheduledAction {
    Backup,
    SaveWorld,
    BroadcastSay(String),
    SetTime(i32),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScheduledTask {
    pub id: u64,
    pub name: String,
    pub interval_secs: u64,
    pub enabled: bool,
    pub action: ScheduledAction,
    pub last_run_epoch_secs: u64,
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct SchedulerDisk {
    next_id: u64,
    tasks: Vec<ScheduledTask>,
}

#[derive(Debug)]
pub struct TaskScheduler {
    next_id: u64,
    tasks: Vec<ScheduledTask>,
}

impl Default for TaskScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskScheduler {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            tasks: Vec::new(),
        }
    }

    pub fn add_task(
        &mut self,
        name: String,
        interval_secs: u64,
        action: ScheduledAction,
        now_epoch_secs: u64,
    ) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.tasks.push(ScheduledTask {
            id,
            name,
            interval_secs: interval_secs.max(5),
            enabled: true,
            action,
            last_run_epoch_secs: now_epoch_secs,
        });
        id
    }

    pub fn remove_task(&mut self, id: u64) -> bool {
        let before = self.tasks.len();
        self.tasks.retain(|t| t.id != id);
        self.tasks.len() < before
    }

    pub fn set_enabled(&mut self, id: u64, enabled: bool) -> bool {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.enabled = enabled;
            return true;
        }
        false
    }

    pub fn list_tasks(&self) -> Vec<ScheduledTask> {
        self.tasks.clone()
    }

    pub fn poll_due(&mut self, now_epoch_secs: u64) -> Vec<ScheduledAction> {
        let mut due = Vec::new();
        for task in &mut self.tasks {
            if !task.enabled {
                continue;
            }
            if now_epoch_secs < task.last_run_epoch_secs {
                task.last_run_epoch_secs = now_epoch_secs;
                continue;
            }
            if now_epoch_secs - task.last_run_epoch_secs >= task.interval_secs {
                task.last_run_epoch_secs = now_epoch_secs;
                due.push(task.action.clone());
            }
        }
        due
    }

    pub fn save_to_dir(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("scheduler.json");
        let tmp = path.with_extension("json.tmp");
        let disk = SchedulerDisk {
            next_id: self.next_id,
            tasks: self.tasks.clone(),
        };
        let json = serde_json::to_vec(&disk).map_err(std::io::Error::other)?;
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn load_from_dir(&mut self, dir: &Path) {
        let path = dir.join("scheduler.json");
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        if let Ok(disk) = serde_json::from_slice::<SchedulerDisk>(&bytes) {
            self.next_id = disk.next_id.max(1);
            self.tasks = disk
                .tasks
                .into_iter()
                .map(|mut t| {
                    t.interval_secs = t.interval_secs.max(5);
                    t
                })
                .collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduler_triggers_due_tasks_and_persists() {
        let mut sched = TaskScheduler::new();
        let id = sched.add_task("AutoBackup".to_string(), 60, ScheduledAction::Backup, 1000);
        assert!(sched.poll_due(1030).is_empty());
        let due = sched.poll_due(1060);
        assert_eq!(due, vec![ScheduledAction::Backup]);
        assert!(sched.poll_due(1090).is_empty());

        let base =
            std::env::temp_dir().join(format!("bedrockdroid_sched_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        sched.save_to_dir(&base).unwrap();

        let mut sched2 = TaskScheduler::new();
        sched2.load_from_dir(&base);
        assert_eq!(sched2.list_tasks().len(), 1);
        assert!(sched2.set_enabled(id, false));
        assert!(sched2.poll_due(2000).is_empty());
        assert!(sched2.remove_task(id));
        assert!(sched2.list_tasks().is_empty());

        let _ = std::fs::remove_dir_all(&base);
    }
}
