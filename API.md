# Ausplit Backend Public API (`ausplit`)

All public items are re-exported at the crate root (`ausplit::*`). Only `src/audio/windows` touches the `windows` crate; the UI should talk exclusively to `AppState` (or `AudioBackend`).

## Error & Result

- `pub type Result<T> = std::result::Result<T, AusplitError>;`
- `pub enum AusplitError`:
  - `AudioInit(String)`
  - `ComError(String)`
  - `DeviceNotFound(String)`
  - `SessionNotFound(String)`
  - `RoutingUnavailable(String)`
  - `InvalidArgument(String)`
  - `ConfigIo(String)`
  - `ProfileNotFound(String)`
  - `ChannelClosed`

## Audio Types & Events (`ausplit::audio`)

- `pub enum DeviceState { Active, Disabled, NotPresent, Unplugged, Unknown }`
- `pub enum ConnectionType { Bluetooth, Wired, Virtual, Unknown }`
- `pub struct AudioDevice { pub id: String, pub name: String, pub is_default: bool, pub state: DeviceState, pub connection_type: ConnectionType }`
- `pub struct DeviceVolume { pub volume: f32, pub muted: bool }`
- `pub struct AudioSession { pub session_id: String, pub pid: u32, pub process_name: String, pub exe_path: Option<String>, pub display_name: String, pub volume: f32, pub muted: bool, pub device_id: String, pub is_active: bool }`
- `pub enum AppTarget { Pid(u32), ProcessName(String) }`
- `pub enum AudioEvent`:
  - `DeviceAdded(AudioDevice)`
  - `DeviceRemoved(String)`
  - `DefaultChanged(String)`
  - `SessionStarted(AudioSession)`
  - `SessionEnded { session_id: String, pid: u32 }`
  - `VolumeChanged { session_id: String, pid: u32, volume: f32, muted: bool }`
- `pub fn normalize_process_name(name: &str) -> String`
- `pub fn match_device_by_name<'a>(devices: &'a [AudioDevice], query: &str) -> Option<&'a AudioDevice>`

## `AudioBackend` Trait & Windows Implementation

- `pub trait AudioBackend: Send + Sync`:
  - `fn list_output_devices(&self) -> Result<Vec<AudioDevice>>`
  - `fn list_audio_sessions(&self) -> Result<Vec<AudioSession>>`
  - `fn set_app_output_device(&self, target: &AppTarget, device_id: &str) -> Result<()>`
  - `fn reset_app_to_default(&self, target: &AppTarget) -> Result<()>`
  - `fn get_app_output_device(&self, target: &AppTarget) -> Result<Option<String>>`
  - `fn set_app_volume(&self, target: &AppTarget, volume: f32) -> Result<()>`
  - `fn set_app_mute(&self, target: &AppTarget, muted: bool) -> Result<()>`
  - `fn get_app_peak_level(&self, target: &AppTarget) -> Result<f32>`
  - `fn get_device_volume(&self, device_id: &str) -> Result<DeviceVolume>`
  - `fn set_device_volume(&self, device_id: &str, volume: f32) -> Result<()>`
  - `fn set_device_mute(&self, device_id: &str, muted: bool) -> Result<()>`
  - `fn subscribe(&self) -> Result<crossbeam_channel::Receiver<AudioEvent>>`
- `pub struct ausplit::audio::windows::WindowsAudioBackend` (`WindowsAudioBackend::new() -> Result<Self>`)

## Profiles & Auto-Rules (`ausplit::profiles`)

- `pub struct ProfileEntry { pub process_name: String, pub device_name: String, pub device_id: Option<String>, pub volume: Option<f32>, pub muted: Option<bool> }`
- `pub struct Profile { pub name: String, pub entries: Vec<ProfileEntry> }`
- `pub struct ProfileManager`:
  - `new(profiles: Vec<Profile>) -> Self` (seeds `Gaming`, `Streaming`, `Chill`)
  - `list_profiles(&self) -> &[Profile]`
  - `get_profile(&self, name: &str) -> Option<&Profile>`
  - `upsert_profile(&mut self, profile: Profile)`
  - `remove_profile(&mut self, name: &str) -> bool`
  - `capture_current_as_profile(&mut self, name: &str, backend: &dyn AudioBackend) -> Result<Profile>`
  - `apply_profile(&self, name: &str, backend: &dyn AudioBackend) -> Result<()>`
  - `save_to_file(&self, path: &Path) -> Result<()>`
  - `load_from_file(path: &Path) -> Result<Self>`
- `pub struct AutoRule { pub id: String, pub process_name: String, pub device_name: String, pub device_id: Option<String>, pub enabled: bool }`
- `pub struct RuleEngine`:
  - `new(rules: Vec<AutoRule>) -> Self`
  - `list_rules(&self) -> &[AutoRule]`
  - `add_rule(&mut self, rule: AutoRule)`
  - `remove_rule(&mut self, id: &str) -> bool`
  - `apply_startup_rules(&self, backend: &dyn AudioBackend) -> Result<()>`
  - `handle_event(&self, event: &AudioEvent, backend: &dyn AudioBackend) -> Result<()>`

## Config (`ausplit::config`)

- `pub struct AppConfig { pub profiles: Vec<Profile>, pub rules: Vec<AutoRule> }`
- `pub fn default_config_path() -> PathBuf` (`%APPDATA%\Ausplit\config.json`)
- `pub fn load_config(path: &Path) -> Result<AppConfig>`
- `pub fn save_config(path: &Path, config: &AppConfig) -> Result<()>`

## Frontend Coordinator (`ausplit::AppState`)

- `pub struct AppState`:
  - `new(backend: Arc<dyn AudioBackend>) -> Result<Self>`
  - `with_config_path(backend: Arc<dyn AudioBackend>, config_path: PathBuf) -> Result<Self>`
  - `list_output_devices(&self) -> Result<Vec<AudioDevice>>`
  - `list_audio_sessions(&self) -> Result<Vec<AudioSession>>`
  - `set_app_output_device(&self, target: &AppTarget, device_id: &str) -> Result<()>`
  - `reset_app_to_default(&self, target: &AppTarget) -> Result<()>`
  - `get_app_output_device(&self, target: &AppTarget) -> Result<Option<String>>`
  - `set_app_volume(&self, target: &AppTarget, volume: f32) -> Result<()>`
  - `set_app_mute(&self, target: &AppTarget, muted: bool) -> Result<()>`
  - `get_app_peak_level(&self, target: &AppTarget) -> Result<f32>`
  - `get_device_volume(&self, device_id: &str) -> Result<DeviceVolume>`
  - `set_device_volume(&self, device_id: &str, volume: f32) -> Result<()>`
  - `set_device_mute(&self, device_id: &str, muted: bool) -> Result<()>`
  - `subscribe(&self) -> Result<crossbeam_channel::Receiver<AudioEvent>>`
  - `list_profiles(&self) -> Result<Vec<Profile>>`
  - `apply_profile(&self, name: &str) -> Result<()>`
  - `capture_current_as_profile(&self, name: &str) -> Result<Profile>`
  - `upsert_profile(&self, profile: Profile) -> Result<()>`
  - `delete_profile(&self, name: &str) -> Result<bool>`
  - `list_rules(&self) -> Result<Vec<AutoRule>>`
  - `add_rule(&self, rule: AutoRule) -> Result<()>`
  - `remove_rule(&self, id: &str) -> Result<bool>`
  - `save_state(&self) -> Result<()>`
