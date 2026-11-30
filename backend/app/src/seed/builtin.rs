//! Built-in theme packages and the startup refresh that keeps existing installs
//! current.
//!
//! The SQL seed describes a fresh installation, but built-in themes also change
//! between releases. A deployment that already exists must receive those changes
//! without recreating the database and without losing which theme was activated.
//!
//! The packages are embedded as zips (`scripts/build-builtin-themes.py` packages
//! `backend/resources/builtin-themes/<id>/`). Parsing them through the normal
//! archive path means the server computes the revision id and the resource digests
//! itself, so nothing here has to hand-maintain content hashes.

use sqlx::AnyPool;

use crate::db::{query, Driver};
use crate::packages::{self, Package};

pub const PACKAGES: &[&[u8]] = &[
    include_bytes!("../../../resources/builtin-themes/org.yin.default.zip"),
    include_bytes!("../../../resources/builtin-themes/org.yin.directory.zip"),
    include_bytes!("../../../resources/builtin-themes/org.yin.glass.zip"),
];

/// Installs every embedded built-in whose revision is not the package's latest
/// revision yet, then repoints activations that used the previous revision.
///
/// Idempotent: with nothing changed, no package is touched. Deliberate rollbacks
/// to an older revision are left alone, because only activations that still point
/// at the revision being superseded are moved.
pub async fn refresh(pool: &AnyPool, driver: Driver) -> Result<Vec<String>, String> {
    let mut updated = Vec::new();

    for bytes in PACKAGES {
        let package = packages::parse_builtin_archive(bytes)?;
        let text_type = if driver == Driver::MySql { "CHAR" } else { "TEXT" };
        let latest: Option<String> = sqlx::query_scalar(&query(
            driver,
            &format!(
                "SELECT CAST(latest_revision AS {text_type}) AS latest_revision FROM package_record_v2 WHERE id = ?"
            ),
        ))
        .bind(&package.manifest.id)
        .fetch_optional(pool)
        .await
        .map_err(|error| error.to_string())?;
        let latest = match latest {
            Some(value) => value,
            // A deployment without the package row is not this function's job.
            None => continue,
        };
        if latest == package.revision {
            continue;
        }

        install(pool, driver, &package).await?;
        mark_verified(pool, driver, &package.revision).await?;
        move_activations(pool, driver, &package.manifest.id, &latest, &package.revision).await?;
        updated.push(format!("{} {}", package.manifest.id, package.manifest.version));
    }

    Ok(updated)
}

async fn install(pool: &AnyPool, driver: Driver, package: &Package) -> Result<(), String> {
    crate::repository::install_package(pool, driver, 0, package).await
}

/// A built-in is trusted by definition: it ships with the binary rather than being
/// installed by a user, so it does not need a detached signature to be treated as
/// verified (which is what grants the implicit sandbox permissions).
async fn mark_verified(pool: &AnyPool, driver: Driver, revision: &str) -> Result<(), String> {
    let mut statement = sqlx::query("UPDATE revision_record_v2 SET verified = ? WHERE id = ?");
    statement = if driver == Driver::Postgres {
        statement.bind(true)
    } else {
        statement.bind(1_i64)
    };
    statement
        .bind(revision)
        .execute(pool)
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

async fn move_activations(
    pool: &AnyPool,
    driver: Driver,
    package_id: &str,
    previous: &str,
    revision: &str,
) -> Result<(), String> {
    let statement = query(
        driver,
        "UPDATE activation_record_v2 \
         SET active_revision_id = ?, \
             last_good_revision_id = CASE WHEN last_good_revision_id = ? THEN ? ELSE last_good_revision_id END \
         WHERE package_id = ? AND active_revision_id = ?",
    );
    sqlx::query(&statement)
        .bind(revision)
        .bind(previous)
        .bind(revision)
        .bind(package_id)
        .bind(previous)
        .execute(pool)
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Logs what the refresh changed; a no-op start prints nothing.
pub fn report(updated: &[String]) {
    if !updated.is_empty() {
        println!("built-in themes: {}", updated.join("; "));
    }
}

#[cfg(test)]
mod tests {
    use super::PACKAGES;
    use crate::packages::parse_builtin_archive;

    /// The embedded zips are built by `scripts/build-builtin-themes.py`; this keeps
    /// a broken package (a stale resource digest, a wrong manifest version, a file
    /// the manifest does not declare) from shipping inside the binary.
    #[test]
    fn embedded_builtins_parse_and_carry_the_fixed_versions() {
        let mut versions = Vec::new();
        for bytes in PACKAGES {
            let package = parse_builtin_archive(bytes).expect("built-in package parses");
            assert!(package.files.contains_key("views/home.mjs"));
            assert!(package.files.contains_key("styles/home.css"));
            versions.push(format!("{} {}", package.manifest.id, package.manifest.version));
        }
        assert!(versions.iter().any(|entry| entry == "org.yin.default 2.3.118"));
        assert!(versions.iter().any(|entry| entry == "org.yin.directory 2.11.41"));
        assert!(versions.iter().any(|entry| entry == "org.yin.glass 2.3.4"));
    }
}
