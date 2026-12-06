use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Lang {
    #[default]
    Es,
    En,
}

impl Lang {
    pub fn from_code(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("en") {
            Self::En
        } else {
            Self::Es
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CicadaEvent {
    PlanCreated,
    PlanConfirmed,
    PlanCancelled,
    RollbackDone,
    Hibernated,
    WokeUp,
    AdminNotice,
}

/// Catálogo bilingüe determinista *bot-free* (0 bots externos, 0 API keys) para Bedrock + Java.
pub fn format_bilingual(lang: Lang, event: CicadaEvent, detail: &str) -> String {
    match (lang, event) {
        (Lang::Es, CicadaEvent::PlanCreated) => {
            format!("[Cicada] Plan experimental creado: {}", detail)
        }
        (Lang::En, CicadaEvent::PlanCreated) => {
            format!("[Cicada] Experimental plan created: {}", detail)
        }
        (Lang::Es, CicadaEvent::PlanConfirmed) => {
            format!("[Cicada] Plan aprobado y en ejecución: {}", detail)
        }
        (Lang::En, CicadaEvent::PlanConfirmed) => {
            format!("[Cicada] Plan approved and running: {}", detail)
        }
        (Lang::Es, CicadaEvent::PlanCancelled) => format!("[Cicada] Plan cancelado: {}", detail),
        (Lang::En, CicadaEvent::PlanCancelled) => format!("[Cicada] Plan cancelled: {}", detail),
        (Lang::Es, CicadaEvent::RollbackDone) => {
            format!("[Cicada] Rollback completado: {}", detail)
        }
        (Lang::En, CicadaEvent::RollbackDone) => format!("[Cicada] Rollback completed: {}", detail),
        (Lang::Es, CicadaEvent::Hibernated) => {
            format!("[Cicada] Modo Experimental hibernado: {}", detail)
        }
        (Lang::En, CicadaEvent::Hibernated) => {
            format!("[Cicada] Experimental mode hibernated: {}", detail)
        }
        (Lang::Es, CicadaEvent::WokeUp) => {
            format!("[Cicada] Modo Experimental reactivado: {}", detail)
        }
        (Lang::En, CicadaEvent::WokeUp) => {
            format!("[Cicada] Experimental mode resumed: {}", detail)
        }
        (Lang::Es, CicadaEvent::AdminNotice) => format!("[Admin] {}", detail),
        (Lang::En, CicadaEvent::AdminNotice) => format!("[Admin] {}", detail),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlayerConsentProfile {
    pub player_id: String,
    pub preferred_lang: Lang,
    pub voice_opt_in: bool,
    pub profile_opt_in: bool,
}

/// Compuerta `VoiceConsent` / `ProfileConsent` fail-closed: nada se persiste sin `opt_in == true`.
#[derive(Debug, Default)]
pub struct ConsentStore {
    profiles: HashMap<String, PlayerConsentProfile>,
}

impl ConsentStore {
    fn profile_path(exp_world_dir: &Path, player_id: &str) -> std::path::PathBuf {
        let clean: String = player_id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let safe = if clean.is_empty() {
            "unknown".to_string()
        } else {
            clean
        };
        exp_world_dir.join("consent").join(format!("{}.json", safe))
    }

    pub fn save_profile(
        &mut self,
        exp_world_dir: &Path,
        profile: PlayerConsentProfile,
    ) -> Result<(), String> {
        if !profile.voice_opt_in && !profile.profile_opt_in {
            return Err(
                "ConsentGate: opt_in explícito requerido antes de persistir perfil".to_string(),
            );
        }
        let path = Self::profile_path(exp_world_dir, &profile.player_id);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_vec(&profile).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        {
            let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
            f.write_all(&json).map_err(|e| e.to_string())?;
            f.sync_all().map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        self.profiles.insert(profile.player_id.clone(), profile);
        Ok(())
    }

    pub fn get_profile(&self, player_id: &str) -> Option<&PlayerConsentProfile> {
        self.profiles.get(player_id)
    }

    pub fn revoke_and_purge(&mut self, exp_world_dir: &Path, player_id: &str) -> bool {
        let removed_ram = self.profiles.remove(player_id).is_some();
        let path = Self::profile_path(exp_world_dir, player_id);
        let removed_disk = if path.exists() {
            std::fs::remove_file(&path).is_ok()
        } else {
            false
        };
        removed_ram || removed_disk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cicada_bilingual_and_consent_gate_fail_closed_and_purge_work() {
        let es = format_bilingual(Lang::Es, CicadaEvent::PlanCreated, "plan_0001");
        let en = format_bilingual(Lang::En, CicadaEvent::PlanCreated, "plan_0001");
        assert!(es.contains("Plan experimental creado"));
        assert!(en.contains("Experimental plan created"));

        let tmp =
            std::env::temp_dir().join(format!("bedrockdroid_cicada_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let mut store = ConsentStore::default();

        // Fail-closed without opt_in
        let denied = PlayerConsentProfile {
            player_id: "Alex".to_string(),
            preferred_lang: Lang::Es,
            voice_opt_in: false,
            profile_opt_in: false,
        };
        assert!(store.save_profile(&tmp, denied).is_err());

        // Allowed with opt_in == true
        let ok_prof = PlayerConsentProfile {
            player_id: "Alex".to_string(),
            preferred_lang: Lang::En,
            voice_opt_in: true,
            profile_opt_in: true,
        };
        store.save_profile(&tmp, ok_prof).unwrap();
        assert!(store.get_profile("Alex").is_some());
        assert!(tmp.join("consent/Alex.json").is_file());

        // Revoke & purge
        assert!(store.revoke_and_purge(&tmp, "Alex"));
        assert!(store.get_profile("Alex").is_none());
        assert!(!tmp.join("consent/Alex.json").exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
