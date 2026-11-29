//! Sections the sync holds (the held-files pass of PR #2479, 2026-11-15;
//! ADR-0042 as amended that day): a view section the sync reads behind a
//! run, so a page's first open of it draws from `sync.held_read` at once and
//! checks the source behind, as it does any read a person made before.
//!
//! One section a kind, and only records that say they are open: Gitea holds
//! each open pull request's *Files*, read again only when the two commits the
//! diff is between moved, or the record's count of line comments did. The adapter says where its mirror record keeps
//! those (`payload #>> path`); the pass compares them with what the held
//! answer's diff stands at ([`crate::view::DiffRange`]'s `base` and `head`),
//! and reads the section through [`Source::view`](crate::Source::view), the
//! read a page makes, so what is held is the page's own answer.
//!
//! Plain data, as every SPI type. An external adapter declares its shape in
//! the descriptor ([`DeclaredHeldShape`], #2679), which the WASM host answers
//! `Source::held_shape` with.

/// Where this adapter's mirror records keep what the held-sections pass plans
/// from, as paths into the kind's stored payload (`payload #>> path`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldShape {
    /// The kind whose records are held (`pr`), and the section of their view
    /// the pass reads (`files`).
    pub kind: &'static str,
    pub section: &'static str,
    /// Where the record names its state, and the state that is open: only an
    /// open record's section is held.
    pub state: &'static [&'static str],
    pub open: &'static str,
    /// Where the record names the two commits the section stands at, each a
    /// whole sha (a pull request's merge base and head): a section is read
    /// again only when either moved, and never for a record that names none.
    pub base: &'static [&'static str],
    pub head: &'static [&'static str],
    /// Where the record counts what the section's threads are made of (a pull
    /// request's line comments), where it does: a section is read again when
    /// the count moved too. `None` reads it again for its commits alone.
    pub count: Option<&'static [&'static str]>,
}

impl HeldShape {
    /// This shape as a descriptor declares it ([`DeclaredHeldShape`]).
    #[must_use]
    pub fn declared(&self) -> DeclaredHeldShape {
        let path = |p: &[&str]| p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        DeclaredHeldShape {
            kind: self.kind.to_owned(),
            section: self.section.to_owned(),
            state: path(self.state),
            open: self.open.to_owned(),
            base: path(self.base),
            head: path(self.head),
            count: self.count.map(path),
        }
    }
}

/// [`HeldShape`] as a descriptor declares it: the descriptor's `held_shape`
/// (#2679, spec #2638), how an external adapter, which has no
/// `Source::held_shape` of its own, says which section of which kind the
/// sync holds between sessions and where its records keep what the pass
/// plans from. Each path is a list of keys into the kind's stored payload
/// (`["head", "sha"]`). [`check`] holds it to its rules (contract battery
/// clause 26).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeclaredHeldShape {
    pub kind: String,
    pub section: String,
    pub state: Vec<String>,
    pub open: String,
    pub base: Vec<String>,
    pub head: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<Vec<String>>,
}

/// Hold a declared held shape to its rules: its kind is one of `kinds` (the
/// descriptor's `entity_kinds`), its section and open state are not blank,
/// and every path has at least one key and no blank one.
///
/// # Errors
///
/// The first rule it breaks, in words.
pub fn check(shape: &DeclaredHeldShape, kinds: &[&str]) -> Result<(), String> {
    let path = |what: &str, path: &[String]| {
        if path.is_empty() || path.iter().any(|key| key.trim().is_empty()) {
            Err(format!(
                "{what} {path:?} must name at least one key, none of them blank"
            ))
        } else {
            Ok(())
        }
    };
    if !kinds.contains(&shape.kind.as_str()) {
        return Err(format!(
            "kind {:?} is not one of the descriptor's entity_kinds",
            shape.kind
        ));
    }
    if shape.section.trim().is_empty() {
        return Err("section must not be blank".to_owned());
    }
    if shape.open.trim().is_empty() {
        return Err("open must not be blank".to_owned());
    }
    path("state", &shape.state)?;
    path("base", &shape.base)?;
    path("head", &shape.head)?;
    if let Some(count) = &shape.count {
        path("count", count)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape() -> DeclaredHeldShape {
        HeldShape {
            kind: "pr",
            section: "files",
            state: &["state"],
            open: "open",
            base: &["merge_base"],
            head: &["head", "sha"],
            count: Some(&["review_comments"]),
        }
        .declared()
    }

    #[test]
    fn a_declared_held_shape_names_a_declared_kind_and_paths_of_keys() {
        let kinds = ["repo", "pr"];
        assert_eq!(check(&shape(), &kinds), Ok(()));
        assert_eq!(shape().head, ["head", "sha"]);
        let broken = |edit: fn(&mut DeclaredHeldShape)| {
            let mut shape = shape();
            edit(&mut shape);
            check(&shape, &kinds).unwrap_err()
        };
        assert!(broken(|s| s.kind = "mr".into()).contains("kind \"mr\""));
        assert!(broken(|s| s.section = " ".into()).contains("section"));
        assert!(broken(|s| s.open = String::new()).contains("open"));
        assert!(broken(|s| s.state.clear()).contains("state"));
        assert!(broken(|s| s.base = vec![String::new()]).contains("base"));
        assert!(broken(|s| s.head.clear()).contains("head"));
        assert!(broken(|s| s.count = Some(vec![])).contains("count"));
        let mut uncounted = shape();
        uncounted.count = None;
        assert_eq!(check(&uncounted, &kinds), Ok(()));
    }

    /// The descriptor's key, as an external adapter writes it.
    #[test]
    fn a_declared_held_shape_reads_from_its_json_without_a_count() {
        let shape: DeclaredHeldShape = serde_json::from_value(serde_json::json!({
            "kind": "pr", "section": "diff", "state": ["state"], "open": "open",
            "base": ["base_sha"], "head": ["head_sha"],
        }))
        .unwrap();
        assert_eq!(shape.count, None);
        assert_eq!(shape.base, ["base_sha"]);
        assert!(serde_json::to_value(&shape).unwrap().get("count").is_none());
    }
}
