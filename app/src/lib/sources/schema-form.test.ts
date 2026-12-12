/**
 * The Add-source form is **generated** from an adapter's `config_schema`
 * (spec §3a), so this module is the only thing standing between a new
 * adapter and a usable form. Everything here is about the two failure modes
 * that matter: a shape the subset does not cover must degrade rather than
 * crash, and a secret must never become a field.
 */
import { describe, expect, test } from "vitest";

import { GITEA_SCHEMA, JIRA_SCHEMA } from "./fixtures";
import { schemaFields, validate } from "./schema-form";

describe("schemaFields", () => {
  test("garbage in, empty out", () => {
    expect(schemaFields(null)).toEqual([]);
    expect(schemaFields(undefined)).toEqual([]);
    expect(schemaFields("nonsense")).toEqual([]);
    expect(schemaFields({ type: "string" })).toEqual([]);
    expect(schemaFields({ type: "object" })).toEqual([]);
    expect(schemaFields({ type: "object", properties: [] })).toEqual([]);
  });

  /**
   * Contract §3: "Nothing secret ever reaches Postgres". `config` is a
   * Postgres column, so an adapter that declares a secret in its config schema
   * would have the form write a token into the database. Failing loudly is the
   * only answer that cannot be ignored — a filtered-out field would leave the
   * adapter apparently working and its credential silently unset.
   */
  test.each(["password", "token", "secret", "api_key", "apiKey", "Passphrase", "private_key"])(
    "a `%s` property is a bug in the adapter, and throws",
    (key) => {
      expect(() => schemaFields({ type: "object", properties: { [key]: { type: "string" } } }))
        .toThrow(/secret/i);
    },
  );

  test("a property whose head noun is not a credential is not a secret", () => {
    // `token_endpoint` is a URL and `secret_scanning` is a Gitea repository
    // flag. The guard reads the *last* word, so it does not refuse to render
    // either adapter's form — a guard that fired on any word would.
    const keys = schemaFields({
      type: "object",
      properties: { token_endpoint: { type: "string" }, secret_scanning: { type: "boolean" } },
    }).map((f) => f.key);
    expect(keys).toEqual(["token_endpoint", "secret_scanning"]);
  });
});

describe("validate", () => {
  test("builds the config object from what the adapter really declares", () => {
    const fields = schemaFields(JIRA_SCHEMA);
    const good = validate(fields, {
      flavor: "datacenter",
      projects: ["PAY", "OPS"],
      jql_filter: "",
      username: "mara",
    });
    expect(good.errors).toEqual({});
    // Empty optional values are omitted, not sent as "" — the adapter's own
    // defaults must be able to apply.
    expect(good.config).toEqual({ flavor: "datacenter", projects: ["PAY", "OPS"], username: "mara" });
    // …and nothing is required, so an untouched form is valid. That is the
    // real Jira form's behaviour, which the invented `required` hid (#124).
    expect(validate(fields, {}).errors).toEqual({});
  });

  test("nothing outside the schema reaches the config object", () => {
    const fields = schemaFields(GITEA_SCHEMA);
    const out = validate(fields, { owners: ["acme"], password: "hunter2" });
    // The switch is in the schema, and a switch is always answered.
    expect(out.config).toEqual({ owners: ["acme"], include_pr_comments: false });
  });
});
