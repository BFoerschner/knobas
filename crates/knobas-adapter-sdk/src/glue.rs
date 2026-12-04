//! The generated `Guest` traits, implemented once for every [`Adapter`]:
//! each WIT function decodes what the host sent, calls the method of the
//! same name, and encodes its answer.

use crate::bindings::exports::knobas::adapter::source::{Guest, GuestAdapter};
use crate::bindings::knobas::adapter::types as wit;
use crate::convert::{self, error_to_wit, from_json, to_json};
use crate::{Adapter, Sink};

/// The `adapter` resource: one [`Adapter`] for one call.
#[doc(hidden)]
pub struct Component<A>(A);

impl<A: Adapter> Guest for A {
    type Adapter = Component<A>;
}

/// `Option<T>` as the `option<json>` the WIT answers with.
fn json_option<T: serde::Serialize>(
    answer: Result<Option<T>, knobas_source::SourceError>,
) -> Result<Option<String>, wit::SourceError> {
    answer
        .map(|value| value.as_ref().map(to_json))
        .map_err(error_to_wit)
}

impl<A: Adapter> GuestAdapter for Component<A> {
    fn new(instance: wit::Instance) -> Self {
        Self(A::new(convert::instance(instance)))
    }

    fn descriptor(&self) -> String {
        to_json(&self.0.descriptor())
    }

    fn test_connection(&self) -> Result<wit::ConnectionInfo, wit::SourceError> {
        self.0
            .test_connection()
            .map(convert::connection_info)
            .map_err(error_to_wit)
    }

    fn sync(&self, cursor: Option<String>) -> Result<String, wit::SourceError> {
        self.0
            .sync(cursor, &mut Sink { _host: () })
            .map_err(error_to_wit)
    }

    fn write(&self, op: String) -> Result<wit::WriteReceipt, wit::SourceError> {
        let op = from_json(&op, "write op").map_err(error_to_wit)?;
        self.0.write(op).map(convert::receipt).map_err(error_to_wit)
    }

    fn reachable_transitions(&self, entity: String) -> Result<Vec<String>, wit::SourceError> {
        self.0.reachable_transitions(&entity).map_err(error_to_wit)
    }

    fn view(
        &self,
        entity: String,
        section: Option<String>,
    ) -> Result<Option<String>, wit::SourceError> {
        json_option(self.0.view(&entity, section.as_deref()))
    }

    fn pipeline_settings(&self, entity: String) -> Result<Option<String>, wit::SourceError> {
        json_option(self.0.pipeline_settings(&entity))
    }

    fn older_runs(
        &self,
        entity: String,
        before: String,
        count: u32,
    ) -> Result<Option<Vec<wit::SyncItem>>, wit::SourceError> {
        self.0
            .older_runs(&entity, &before, count)
            .map(|runs| runs.map(|runs| runs.into_iter().map(convert::item).collect()))
            .map_err(error_to_wit)
    }

    fn run_chain(&self, run: String) -> Result<Option<Vec<wit::RunChainStep>>, wit::SourceError> {
        self.0
            .run_chain(&run)
            .map(|steps| {
                steps.map(|steps| steps.into_iter().map(convert::run_chain_step).collect())
            })
            .map_err(error_to_wit)
    }

    fn run_log(
        &self,
        entity: String,
        from: Option<u64>,
        count: u32,
    ) -> Result<Option<String>, wit::SourceError> {
        json_option(self.0.run_log(&entity, from, count))
    }

    fn run_tests(&self, entity: String) -> Result<Option<String>, wit::SourceError> {
        json_option(self.0.run_tests(&entity))
    }

    fn test_history(
        &self,
        entity: String,
        test: String,
    ) -> Result<Option<String>, wit::SourceError> {
        json_option(self.0.test_history(&entity, &test))
    }

    fn run_artifacts(
        &self,
        entity: String,
        path: String,
    ) -> Result<Option<String>, wit::SourceError> {
        json_option(self.0.run_artifacts(&entity, &path))
    }

    fn artifact_preview(
        &self,
        entity: String,
        path: String,
    ) -> Result<Option<String>, wit::SourceError> {
        json_option(self.0.artifact_preview(&entity, &path))
    }
}

/// `query` (1.2.0): a free function, so it constructs its own instance.
#[cfg(not(feature = "v1_0"))]
impl<A: Adapter> crate::bindings::exports::knobas::adapter::query::Guest for A {
    fn translate_query(
        instance: wit::Instance,
        saved_view: String,
    ) -> Result<Option<String>, wit::SourceError> {
        let view: serde_json::Value = from_json(&saved_view, "saved view").map_err(error_to_wit)?;
        json_option(A::new(convert::instance(instance)).translate_query(&view))
    }
}

/// `downloads` (1.1.0): a free function, as `query` is.
#[cfg(not(feature = "v1_0"))]
impl<A: Adapter> crate::bindings::exports::knobas::adapter::downloads::Guest for A {
    fn download(
        instance: wit::Instance,
        entity: String,
        target: String,
    ) -> Result<bool, wit::SourceError> {
        // From 1.8.0 a target may be an attachment (#2673).
        #[cfg(not(any(feature = "v1_3", feature = "v1_5", feature = "v1_6", feature = "v1_7")))]
        if let Some((url, name)) = crate::family::byte_reads::attachment_target(&target) {
            return A::new(convert::instance(instance))
                .download_attachment(&entity, &url, &name, &mut crate::DownloadSink { _host: () })
                .map_err(error_to_wit);
        }
        let target = from_json(&target, "download target").map_err(error_to_wit)?;
        A::new(convert::instance(instance))
            .download(&entity, &target, &mut crate::DownloadSink { _host: () })
            .map_err(error_to_wit)
    }
}

/// `refresh` (1.4.0, #2101): a free function, as `query` is.
#[cfg(not(any(feature = "v1_0", feature = "v1_3")))]
impl<A: Adapter> crate::bindings::exports::knobas::adapter::refresh::Guest for A {
    fn refresh(
        instance: wit::Instance,
        entity: String,
    ) -> Result<crate::bindings::exports::knobas::adapter::refresh::RefreshAnswer, wit::SourceError>
    {
        A::new(convert::instance(instance))
            .refresh(&entity)
            .map(refresh_answer)
            .map_err(error_to_wit)
    }
}

/// A refresh's answer as `refresh.refresh-answer`: `refresh.refresh`'s, and
/// from 1.10.0 `payload-refresh.refresh-with-payload`'s (#2778).
#[cfg(not(any(feature = "v1_0", feature = "v1_3")))]
pub(crate) fn refresh_answer(
    answer: knobas_source::RefreshAnswer,
) -> crate::bindings::exports::knobas::adapter::refresh::RefreshAnswer {
    use crate::bindings::exports::knobas::adapter::refresh::RefreshAnswer as Wit;
    use knobas_source::RefreshAnswer;
    match answer {
        RefreshAnswer::Item(item) => Wit::Item(convert::item(item)),
        RefreshAnswer::Gone => Wit::Gone,
        RefreshAnswer::NotOffered => Wit::NotOffered,
    }
}

/// `docs` (1.5.0, #2442): a free function, with no instance at all. A
/// payload that is not JSON is no content, as a kind the adapter does not
/// draw is.
#[cfg(not(any(feature = "v1_0", feature = "v1_3")))]
use crate::bindings::exports::knobas::adapter::docs;

/// The docs writes (1.5.0, #2443) beside it, as free functions too.
#[cfg(not(any(feature = "v1_0", feature = "v1_3")))]
impl<A: Adapter> docs::Guest for A {
    fn project(kind: String, payload: String) -> Option<String> {
        let payload: serde_json::Value = serde_json::from_str(&payload).ok()?;
        A::project(&kind, &payload).as_ref().map(to_json)
    }

    /// A payload that is not JSON has no section to edit.
    fn edit_section(
        kind: String,
        payload: String,
        number: u32,
        text: String,
    ) -> Result<docs::SectionEdit, docs::EditRefused> {
        use knobas_source::docs::{EditRefused, SectionRefusal};
        let payload: serde_json::Value =
            serde_json::from_str(&payload).map_err(|_| docs::EditRefused::Missing)?;
        A::edit_section(&kind, &payload, number, &text)
            .map(|edit| docs::SectionEdit {
                body: edit.body,
                base_version: edit.base_version,
            })
            .map_err(|refused| match refused {
                EditRefused::Missing => docs::EditRefused::Missing,
                EditRefused::Section(refusal) => docs::EditRefused::Section(match refusal {
                    SectionRefusal::Table => docs::SectionRefusal::Table,
                    SectionRefusal::Code => docs::SectionRefusal::Code,
                    SectionRefusal::Macro => docs::SectionRefusal::Macro,
                    SectionRefusal::Formatting => docs::SectionRefusal::Formatting,
                }),
            })
    }

    fn body_from_text(text: String) -> String {
        A::body_from_text(&text)
    }
}

/// `tickets` (1.6.0, ADR-0054): free functions, as `query` is.
#[cfg(not(any(feature = "v1_0", feature = "v1_3", feature = "v1_5")))]
impl<A: Adapter> crate::bindings::exports::knobas::adapter::tickets::Guest for A {
    fn ticket_fields(
        instance: wit::Instance,
        entity: String,
    ) -> Result<Option<String>, wit::SourceError> {
        json_option(A::new(convert::instance(instance)).ticket_fields(&entity))
    }

    fn field_options(
        instance: wit::Instance,
        entity: String,
        field: String,
        typed: String,
    ) -> Result<Option<String>, wit::SourceError> {
        json_option(A::new(convert::instance(instance)).field_options(&entity, &field, &typed))
    }
}

/// The `tickets` glue on the host target (ux30 end gate, mutants): what an
/// adapter answers is what crosses, for the instance and the entity the host
/// named. A glue that dropped the answer would leave every WASM adapter's
/// tickets read only in knobas.
#[cfg(test)]
#[cfg(not(any(feature = "v1_0", feature = "v1_3", feature = "v1_5")))]
mod tests {
    use crate::bindings::exports::knobas::adapter::tickets::Guest as Tickets;
    use crate::bindings::knobas::adapter::types as wit;
    use crate::{
        Adapter, ConnectionInfo, Cursor, Instance, Sink, SourceDescriptor, SourceError, WriteOp,
        WriteReceipt,
    };
    use knobas_source::ticket::{
        FieldOption, FieldOptions, TicketField, TicketFieldKind, TicketFields,
    };

    /// Answers with what it was asked, so the test sees the call's inputs
    /// arrive as well as its answer leave.
    struct Echo(Instance);

    impl Adapter for Echo {
        fn new(instance: Instance) -> Self {
            Self(instance)
        }
        fn descriptor(&self) -> SourceDescriptor {
            unreachable!("not called by `tickets`")
        }
        fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
            unreachable!("not called by `tickets`")
        }
        fn sync(&self, _: Option<Cursor>, _: &mut Sink) -> Result<Cursor, SourceError> {
            unreachable!("not called by `tickets`")
        }
        fn write(&self, _: WriteOp) -> Result<WriteReceipt, SourceError> {
            unreachable!("not called by `tickets`")
        }
        fn reachable_transitions(&self, _: &str) -> Result<Vec<String>, SourceError> {
            unreachable!("not called by `tickets`")
        }
        fn view(
            &self,
            _: &str,
            _: Option<&str>,
        ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
            unreachable!("not called by `tickets`")
        }
        fn ticket_fields(&self, entity: &str) -> Result<Option<TicketFields>, SourceError> {
            if entity.ends_with("NONE") {
                return Ok(None);
            }
            Ok(Some(TicketFields {
                fields: vec![TicketField {
                    id: "title".to_owned(),
                    label: format!("{} {entity}", self.0.display_name),
                    kind: TicketFieldKind::Text,
                    value: serde_json::json!("Retry failed SEPA payouts"),
                    shown: None,
                    required: true,
                    readonly: None,
                }],
            }))
        }
        fn field_options(
            &self,
            entity: &str,
            field: &str,
            typed: &str,
        ) -> Result<Option<FieldOptions>, SourceError> {
            if field == "none" {
                return Ok(None);
            }
            Ok(Some(FieldOptions {
                options: vec![FieldOption {
                    value: format!("{entity}/{field}"),
                    label: typed.to_owned(),
                    hint: Some(self.0.id.clone()),
                }],
                complete: true,
            }))
        }
    }

    fn instance() -> wit::Instance {
        wit::Instance {
            id: "jira-work".to_owned(),
            kind: "echo".to_owned(),
            display_name: "Work".to_owned(),
            base_url: "https://jira.example".to_owned(),
            config: "{}".to_owned(),
        }
    }

    #[test]
    fn a_tickets_fields_cross_as_the_adapter_answered_them() {
        let json = <Echo as Tickets>::ticket_fields(instance(), "jira-work:PAY-231".to_owned())
            .expect("no error")
            .expect("some fields");
        let fields: TicketFields = serde_json::from_str(&json).expect("the fields' json");
        assert_eq!(fields.fields.len(), 1);
        assert_eq!(fields.fields[0].id, "title");
        assert_eq!(fields.fields[0].label, "Work jira-work:PAY-231");
        assert_eq!(fields.fields[0].value, "Retry failed SEPA payouts");

        let none = <Echo as Tickets>::ticket_fields(instance(), "jira-work:NONE".to_owned())
            .expect("no error");
        assert_eq!(none, None, "no edits offered stays none");
    }

    #[test]
    fn a_fields_options_cross_as_the_adapter_answered_them() {
        let json = <Echo as Tickets>::field_options(
            instance(),
            "jira-work:PAY-231".to_owned(),
            "assignee".to_owned(),
            "pri".to_owned(),
        )
        .expect("no error")
        .expect("some options");
        let options: FieldOptions = serde_json::from_str(&json).expect("the options' json");
        assert!(options.complete);
        assert_eq!(
            options.options,
            [FieldOption {
                value: "jira-work:PAY-231/assignee".to_owned(),
                label: "pri".to_owned(),
                hint: Some("jira-work".to_owned()),
            }]
        );

        let none = <Echo as Tickets>::field_options(
            instance(),
            "jira-work:PAY-231".to_owned(),
            "none".to_owned(),
            String::new(),
        )
        .expect("no error");
        assert_eq!(none, None, "a field with no list stays none");
    }
}
