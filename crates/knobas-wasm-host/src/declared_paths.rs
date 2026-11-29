//! The declared paths of `knobas:adapter@1.8.0` (spec #2638, milestone 4):
//! the optional paths a kind gained in place of the fixed payload keys the
//! shell read before (#2682 the thread, #2684 the parent's key, #2683 the
//! accounts a record mentions outside its thread). They travel
//! inside the descriptor's `payload_paths`, so nothing new crosses the WIT;
//! this module only drops them from a component built before 1.8.0, which
//! could not have declared them (`source::descriptor` drops `web_sign_in`
//! the same way). A later declared path joins [`trim`].

use knobas_source::SourceDescriptor;

use crate::Version;

/// Drop from `descriptor` each declared path a component built against
/// `version` could not have declared.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    if version.major == 1 && version.minor < 8 {
        for paths in &mut descriptor.payload_paths {
            paths.comments.clear();
            paths.mentions.clear();
            for parent in &mut paths.parent {
                parent.key.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knobas_source::{CommentPath, KindPaths, ListPath, ParentPath, PayloadPath};

    fn declaring() -> SourceDescriptor {
        let mut descriptor = crate::placeholder_descriptor();
        descriptor.payload_paths = vec![KindPaths {
            kind: "ticket".into(),
            parent: vec![ParentPath {
                kind: "ticket".into(),
                at: PayloadPath::of(["moored_under"]),
                names: vec![PayloadPath::of(["ref"])],
                key: vec![PayloadPath::of(["ref"])],
            }],
            comments: vec![CommentPath {
                at: PayloadPath::of(["remarks"]),
                ..CommentPath::default()
            }],
            mentions: vec![ListPath {
                at: PayloadPath::of(["pinged"]),
                entry: PayloadPath::of(["handle"]),
            }],
            ..KindPaths::default()
        }];
        descriptor
    }

    /// A 1.7.0 component's thread, mentions and parent key are dropped, its
    /// parent kept; a 1.8.0 component keeps them all.
    #[test]
    fn an_older_component_declares_no_thread_and_no_parent_key() {
        let older = Version {
            major: 1,
            minor: 7,
            patch: 0,
        };
        let mut descriptor = declaring();
        trim(older, &mut descriptor);
        let paths = &descriptor.payload_paths[0];
        assert!(paths.comments.is_empty());
        assert!(paths.mentions.is_empty());
        assert!(paths.parent[0].key.is_empty());
        assert_eq!(paths.parent[0].at, PayloadPath::of(["moored_under"]));

        let current = Version {
            major: 1,
            minor: 8,
            patch: 0,
        };
        let mut descriptor = declaring();
        trim(current, &mut descriptor);
        assert_eq!(descriptor.payload_paths, declaring().payload_paths);
    }
}
