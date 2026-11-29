//! The fixture's pages from the mirror first (#2677): the pull request's
//! page drawn from its record, and the repository's `branches` and
//! `commits` drawn from the records under it, the same rows its own read
//! answers. [`describe`] declares the two listings in every build, so the
//! host's tests see an older build's dropped.
//!
//! * **`"mirror_fetch": true`** makes each drawing call first send
//!   `GET <base_url>/mirror/<key>`, which the host refuses: the call then
//!   draws nothing.
//! * **`"diffs_behind": true`** makes the pull request's view leave a note
//!   per changed file, `diff:1:<path>`; the follow-up
//!   ([`crate::family::follow_up`]) sends `GET <base_url>/pulls/1/diffs/<path>`
//!   and keeps the file's diff under the note. *Files* is then drawn from
//!   the kept diffs, and a file not kept is read with the same request first.

use knobas_adapter_sdk::SourceDescriptor;
use knobas_adapter_sdk::spi::mirror::MirrorListing;

/// The repository's sections drawn from the records under it, and the kind
/// each holds.
pub(crate) const LISTINGS: [(&str, &str); 2] = [("branches", "branch"), ("commits", "commit")];

/// This module's keys in the fixture's descriptor: the repository's two
/// listings.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    descriptor.mirror_listings = LISTINGS
        .iter()
        .map(|(section, holds)| MirrorListing {
            kind: "repo".into(),
            section: Some((*section).into()),
            holds: (*holds).into(),
        })
        .collect();
}

#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
mod current {
    use knobas_adapter_sdk::SourceError;
    use knobas_adapter_sdk::spi::view::SourceView;

    use super::LISTINGS;
    use crate::{Fixture, code, decoded, fetch};

    /// The pull request's key.
    fn pr_key() -> String {
        format!("{}#{}", code::REPO, code::PR_NUMBER)
    }

    /// Under `"mirror_fetch"`: the request the host refuses. `false` when
    /// it was refused, and the call draws nothing.
    fn may_draw(fixture: &Fixture, key: &str) -> bool {
        if !fixture.mirror_fetch || fixture.base_url.is_empty() {
            return true;
        }
        let url = format!("{}/mirror/{key}", fixture.base_url);
        fetch::send(&wasip2::http::types::Method::Get, &url, b"").is_ok()
    }

    /// The pull request's page from its record: *Overview*'s branches and
    /// state, a muted line for the description only the instance holds,
    /// and *Files* deferred, its count unknown to the record.
    pub(crate) fn mirror_view(
        fixture: &Fixture,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<SourceView> {
        let key = fixture.key(entity)?;
        if key != pr_key() || section.is_some() || !may_draw(fixture, key) {
            return None;
        }
        payload.get("number")?.as_u64()?;
        let text = |name: &str| payload.get(name).and_then(serde_json::Value::as_str);
        let fact = |label: &str, value: &str| serde_json::json!({ "label": label, "value": value, "tone": null });
        Some(decoded(serde_json::json!({
            "sections": [
                {
                    "id": "overview", "title": "Overview", "count": null, "deferred": false,
                    "blocks": [
                        { "type": "facts", "facts": [
                            fact("From", text("head")?),
                            fact("Into", text("base")?),
                            fact("State", text("state")?),
                        ] },
                        muted("The description is read from the instance; the last sync holds none."),
                    ],
                },
                {
                    "id": "diff", "title": "Files", "count": null, "deferred": true,
                    "blocks": [],
                },
            ],
            "actions": [],
        })))
    }

    fn muted(title: &str) -> serde_json::Value {
        serde_json::json!({ "type": "entities", "title": null, "rows": [{
            "entity_id": null, "title": title, "meta": null, "tone": "muted",
            "chip": null, "url": null,
        }] })
    }

    /// The repository's `branches` or `commits` from its record and the
    /// records under it; `None` for another entity or section, and where no
    /// record under it is synced yet.
    pub(crate) fn mirror_listing(
        fixture: &Fixture,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        under: &[serde_json::Value],
    ) -> Option<SourceView> {
        let key = fixture.key(entity)?;
        if key != code::REPO || !may_draw(fixture, key) {
            return None;
        }
        listing(&fixture.id, section?, payload, under)
    }

    /// The rows of `section` over the repository's record and the records
    /// under it: the branches, the default first and then by name, each by
    /// its head's short sha; the default branch's commits, each by its
    /// message.
    fn listing(
        source: &str,
        section: &str,
        repo: &serde_json::Value,
        under: &[serde_json::Value],
    ) -> Option<SourceView> {
        let text = |record: &serde_json::Value, name: &str| {
            record
                .get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        let full_name = text(repo, "full_name")?;
        let default = text(repo, "default_branch")?;
        let short = |sha: &str| sha.chars().take(7).collect::<String>();
        let (title, mut rows): (&str, Vec<(String, serde_json::Value)>) = match section {
            "branches" => (
                "Branches",
                under
                    .iter()
                    .filter_map(|branch| {
                        let name = text(branch, "name")?;
                        let sha = text(branch, "head_sha")?;
                        let order = format!("{}{name}", u8::from(name != default));
                        Some((
                            order,
                            serde_json::json!({
                                "entity_id": format!("{source}:{full_name}@refs/heads/{name}"),
                                "title": name,
                                "meta": short(&sha),
                                "tone": (name == default).then_some("info"),
                                "chip": (name == default).then_some("default"),
                                "url": null,
                            }),
                        ))
                    })
                    .collect(),
            ),
            "commits" => (
                "Commits",
                under
                    .iter()
                    .filter(|commit| text(commit, "branch").as_deref() == Some(default.as_str()))
                    .filter_map(|commit| {
                        let sha = text(commit, "sha")?;
                        Some((
                            sha.clone(),
                            serde_json::json!({
                                "entity_id": format!("{source}:{full_name}@{sha}"),
                                "title": text(commit, "message").unwrap_or_else(|| short(&sha)),
                                "meta": short(&sha),
                                "tone": null,
                                "chip": null,
                                "url": null,
                            }),
                        ))
                    })
                    .collect(),
            ),
            _ => return None,
        };
        if rows.is_empty() {
            return None;
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        let rows: Vec<serde_json::Value> = rows.into_iter().map(|(_, row)| row).collect();
        Some(decoded(serde_json::json!({
            "sections": [{
                "id": section, "title": title, "count": rows.len(), "deferred": false,
                "blocks": [{ "type": "entities", "title": null, "rows": rows }],
            }],
            "actions": [],
        })))
    }

    /// The fixture's own read of what this module draws, before the code
    /// host's other views: the repository's listings over its own corpus,
    /// and, under `"diffs_behind"`, the pull request's view leaving its
    /// notes and *Files* drawn from the kept diffs. `None` for anything
    /// else.
    pub(crate) fn read(
        fixture: &Fixture,
        key: &str,
        section: Option<&str>,
    ) -> Option<Result<SourceView, SourceError>> {
        if !fixture.code {
            return None;
        }
        if key == code::REPO
            && let Some(section) = section.filter(|s| LISTINGS.iter().any(|(l, _)| l == s))
        {
            let items = code::items(&fixture.id);
            let record = |kind: &str| {
                items
                    .iter()
                    .filter(|item| item.kind == kind)
                    .map(|item| item.payload.clone())
                    .collect::<Vec<_>>()
            };
            let holds = LISTINGS.iter().find(|(l, _)| *l == section)?.1;
            let repo = record("repo").into_iter().next()?;
            return listing(&fixture.id, section, &repo, &record(holds)).map(Ok);
        }
        if !fixture.diffs_behind || key != pr_key() {
            return None;
        }
        match section {
            None => {
                let view = code::view(key, None)?.map_err(SourceError::protocol);
                for (path, _) in code::pr_file_diffs() {
                    knobas_adapter_sdk::follow_up::leave(&format!(
                        "diff:{}:{path}",
                        code::PR_NUMBER
                    ));
                }
                Some(view)
            }
            Some("diff") => Some(files(fixture)),
            Some(_) => None,
        }
    }

    /// *Files* from the kept diffs; a file not kept read first.
    fn files(fixture: &Fixture) -> Result<SourceView, SourceError> {
        let mut diff = String::new();
        for (path, part) in code::pr_file_diffs() {
            let note = format!("diff:{}:{path}", code::PR_NUMBER);
            match knobas_adapter_sdk::memory::get_text(&note) {
                Some(kept) => diff.push_str(&kept),
                None => {
                    fetch_diff(fixture, &path)?;
                    diff.push_str(&part);
                }
            }
        }
        Ok(code::pr_files_section(&diff))
    }

    /// `GET <base_url>/pulls/1/diffs/<path>`, where a base URL is set.
    pub(crate) fn fetch_diff(fixture: &Fixture, path: &str) -> Result<(), SourceError> {
        if fixture.base_url.is_empty() {
            return Ok(());
        }
        let url = format!(
            "{}/pulls/{}/diffs/{path}",
            fixture.base_url,
            code::PR_NUMBER
        );
        fetch::send(&wasip2::http::types::Method::Get, &url, b"")
            .map(drop)
            .map_err(SourceError::Unreachable)
    }

    /// The follow-up of a note `diff:1:<path>`: fetch the file's diff and
    /// keep it, unless it is kept already. `None` for another note.
    pub(crate) fn follow_up(fixture: &Fixture, note: &str) -> Option<Result<(), SourceError>> {
        let path = note.strip_prefix(&format!("diff:{}:", code::PR_NUMBER))?;
        if knobas_adapter_sdk::memory::get(note).is_some() {
            return Some(Ok(()));
        }
        let (_, part) = code::pr_file_diffs().into_iter().find(|(p, _)| p == path)?;
        Some(fetch_diff(fixture, path).and_then(|()| {
            knobas_adapter_sdk::memory::set_text(note, &part).map_err(SourceError::protocol)
        }))
    }
}

#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) use current::{follow_up, mirror_listing, mirror_view, read};
