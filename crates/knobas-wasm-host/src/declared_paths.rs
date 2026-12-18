//! The declared paths of `knobas:adapter@1.8.0` (spec #2638, milestone 4):
//! the optional paths a kind gained in place of the fixed payload keys the
//! shell read before (#2682 the thread, #2684 the parent's key, #2685 the
//! recorded links, #2686 a monitor's address, a run's status text and the
//! config key naming a source's projects, #2683 the accounts a record
//! mentions outside its thread). They travel
//! inside the descriptor's `payload_paths`, so nothing new crosses the WIT;
//! this module only drops them from a component built before 1.8.0, which
//! could not have declared them (`source::descriptor` drops `web_sign_in`
//! the same way). 1.8.0's descriptor constants (#2654: a kind's editor name
//! and the source's search aliases) are dropped here too, and a kind's
//! `searchable` from a component built before 1.20.0 (#3050), and a kind's
//! `leaves_with_parent` (#2855) and `unread` (#3020), and the descriptor's
//! `compares_read` (#2966), from one built before 1.21.0. A later declared
//! path or descriptor key joins [`trim`].

use knobas_source::SourceDescriptor;

use crate::Version;

/// The interface version a kind may say it is not searchable from (#3050):
/// an older component's every kind is searchable, whatever its JSON says.
pub(crate) const SEARCHABLE_FROM: Version = Version {
    major: 1,
    minor: 20,
    patch: 0,
};

/// The interface version a kind may say its items leave with their parent
/// from (#2855): an older component's items stay, whatever its JSON says.
pub(crate) const LEAVES_WITH_PARENT_FROM: Version = Version {
    major: 1,
    minor: 21,
    patch: 0,
};

/// The interface version a kind may say its items can be read from (#3020):
/// an older component's items are never unread, whatever its JSON says. A
/// count of its rail that names what can be read is dropped by
/// `family::pages::trim_rail`, from the same version.
pub(crate) const UNREAD_FROM: Version = Version {
    major: 1,
    minor: 21,
    patch: 0,
};

/// The interface version a source action may be declared as comparing the
/// values as read from (#2966): an older component's every save holds on the
/// whole record, whatever its JSON says.
pub(crate) const COMPARES_READ_FROM: Version = Version {
    major: 1,
    minor: 21,
    patch: 0,
};

/// Drop from `descriptor` each declared path a component built against
/// `version` could not have declared.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    if version.before(COMPARES_READ_FROM) {
        descriptor.compares_read.clear();
    }
    if version.before(LEAVES_WITH_PARENT_FROM) {
        for paths in &mut descriptor.payload_paths {
            paths.leaves_with_parent = false;
        }
    }
    if version.before(UNREAD_FROM) {
        for paths in &mut descriptor.payload_paths {
            paths.unread.clear();
        }
    }
    if version.before(SEARCHABLE_FROM) {
        for kind in &mut descriptor.entity_kinds {
            kind.searchable = true;
        }
    }
    if version.before(crate::FAMILIES_FROM) {
        // An older component names its editors by drawing the page and
        // takes no alias (#2654).
        descriptor.search_aliases.clear();
        for paths in &mut descriptor.payload_paths {
            paths.editor_name.clear();
            paths.comments.clear();
            paths.mentions.clear();
            paths.links.clear();
            paths.address.clear();
            paths.status_text.clear();
            paths.config_projects = None;
            paths.view_kind.clear();
            paths.view_id.clear();
            paths.view_query.clear();
            paths.view_columns.clear();
            paths.view_keys.clear();
            for parent in &mut paths.parent {
                parent.key.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knobas_source::{CommentPath, KindPaths, LinkPath, ListPath, ParentPath, PayloadPath};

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
            links: vec![LinkPath {
                at: PayloadPath::of(["ties"]),
                ..LinkPath::default()
            }],
            address: vec![PayloadPath::of(["watches"])],
            status_text: vec![PayloadPath::of(["verdict"])],
            config_projects: Some("harbours".into()),
            view_kind: vec![PayloadPath::of(["shape"])],
            view_id: vec![PayloadPath::of(["code"])],
            view_query: vec![PayloadPath::of(["effective"])],
            view_columns: vec![PayloadPath::of(["lanes"])],
            view_keys: vec![ListPath {
                at: PayloadPath::of(["items"]),
                entry: PayloadPath::of(["ref"]),
            }],
            editor_name: vec![PayloadPath::of(["signed_by"])],
            ..KindPaths::default()
        }];
        descriptor.search_aliases = vec!["berth".into()];
        descriptor
    }

    /// A 1.20.0 component's items stay when their parent leaves, whatever
    /// its descriptor says; a 1.21.0 component's leave with it (#2855).
    #[test]
    fn a_component_before_1_21_declares_no_kind_that_leaves_with_its_parent() {
        for (minor, kept) in [(20, false), (21, true)] {
            let mut descriptor = declaring();
            descriptor.payload_paths[0].leaves_with_parent = true;
            trim(
                Version {
                    major: 1,
                    minor,
                    patch: 0,
                },
                &mut descriptor,
            );
            assert_eq!(
                descriptor.payload_paths[0].leaves_with_parent, kept,
                "1.{minor}.0"
            );
        }
    }

    /// A 1.20.0 component's items are never unread, whatever its descriptor
    /// says; a 1.21.0 component's are in the tones it says (#3020).
    #[test]
    fn a_component_before_1_21_declares_no_kind_whose_items_can_be_read() {
        use knobas_source::Tone;
        for (minor, kept) in [(20, vec![]), (21, vec![Tone::Err])] {
            let mut descriptor = declaring();
            descriptor.payload_paths[0].unread = vec![Tone::Err];
            trim(
                Version {
                    major: 1,
                    minor,
                    patch: 0,
                },
                &mut descriptor,
            );
            assert_eq!(descriptor.payload_paths[0].unread, kept, "1.{minor}.0");
        }
    }

    /// A 1.20.0 component declares no save whose values as read it compares,
    /// whatever its descriptor says; a 1.21.0 component does (#2966).
    #[test]
    fn a_component_before_1_21_compares_no_save() {
        for (minor, kept) in [(20, false), (21, true)] {
            let mut descriptor = declaring();
            descriptor.compares_read = vec!["save_berth".into()];
            trim(
                Version {
                    major: 1,
                    minor,
                    patch: 0,
                },
                &mut descriptor,
            );
            assert_eq!(!descriptor.compares_read.is_empty(), kept, "1.{minor}.0");
        }
    }

    /// A 1.7.0 component's thread, mentions, parent key, links, address,
    /// status text, projects key, editor name and search aliases are dropped, its parent kept; a 1.8.0
    /// component keeps them all.
    #[test]
    fn an_older_component_declares_none_of_the_paths_1_8_added() {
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
        assert!(paths.links.is_empty());
        assert!(paths.address.is_empty());
        assert!(paths.status_text.is_empty());
        assert_eq!(paths.config_projects, None);
        assert!(paths.view_kind.is_empty());
        assert!(paths.view_id.is_empty());
        assert!(paths.view_query.is_empty());
        assert!(paths.view_columns.is_empty());
        assert!(paths.view_keys.is_empty());
        assert!(paths.editor_name.is_empty());
        assert!(descriptor.search_aliases.is_empty());
        assert_eq!(paths.parent[0].at, PayloadPath::of(["moored_under"]));

        let current = Version {
            major: 1,
            minor: 8,
            patch: 0,
        };
        let mut descriptor = declaring();
        trim(current, &mut descriptor);
        assert_eq!(descriptor.payload_paths, declaring().payload_paths);
        assert_eq!(descriptor.search_aliases, ["berth"]);
    }
}
