//! A durable intent precedes each write to an external native credential store.
//! All changes to the intent and profile are serialized by the home lock.
use super::*;
use mooseoft_platform::{create_state, remove_state};
use std::os::unix::fs::MetadataExt;

const INTENT: &str = ".native-enrollment";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    directory: (u64, u64),
    evidence: String,
}

fn directory_id(home: &Path) -> Result<(u64, u64)> {
    let dir = open_home(home, false)?.into_std_file().metadata()?;
    Ok((dir.dev(), dir.ino()))
}

pub(super) fn begin(home: &Path, card: &Card) -> Result<()> {
    ensure!(
        !Protected::system_entry_exists(&store_id(card))?,
        "device generation already exists in the native store"
    );
    let intent = Intent {
        directory: directory_id(home)?,
        evidence: hex::encode(card.evidence()),
    };
    create_state(&home.join(INTENT), &serde_json::to_vec(&intent)?)
}

pub(super) fn reconcile(home: &Path) -> Result<()> {
    let path = home.join(INTENT);
    let file = match open_state(&path) {
        Err(e) if is_missing(&e) => return Ok(()),
        result => result?,
    };
    let intent: Intent = serde_json::from_slice(&bounded_read(file, 160 * 1024)?)?;
    // A copy in a different profile home has no authority over the source home's credential.
    if intent.directory == directory_id(home)? {
        let card = Card::verify(&hex::decode(intent.evidence)?)?;
        let installed = match read_stored(&profile_path(home, card.fingerprint())) {
            Ok(stored) => {
                let current = Card::verify(&hex::decode(stored.evidence)?)?;
                stored.credentials.is_system_entry() && store_id(&current) == store_id(&card)
            }
            Err(e) if is_missing(&e) => false,
            Err(e) => return Err(e),
        };
        // Establish the observed directory state durably before retiring an external key.
        mooseoft_platform::sync_parent(&path)?;
        if !installed {
            Protected::remove_system_entry(&store_id(&card))?;
        }
    }
    remove_state(&path)
}
