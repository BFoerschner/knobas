<!--
  What an external adapter's release is and may do (#2031), as the install
  and the update dialogs show it before the reader confirms: its version and
  release, where it came from, the roles it claims, every host it may reach,
  the limits it asks for, and beside them each permission it asks for (#2659,
  ADR-0065), the author's sentence quoted as theirs. The words are
  `adapter-preview.ts`'s.
-->
<script lang="ts">
  import type { AdapterPreview } from "../../ipc/sources";
  import { limitsLine, PERMISSIONS_NOTE, permissionLine, reach, rolesLine } from "./adapter-preview";

  let { preview }: { preview: AdapterPreview } = $props();
</script>

<dl class="tf-facts">
  <dt>Version</dt>
  <dd>{preview.adapter_version} · {preview.tag ?? "no release"}</dd>
  <dt>From</dt>
  <dd class="tf-ext-from">{preview.source_url}</dd>
  <dt>Roles</dt>
  <dd>{rolesLine(preview.roles)}</dd>
  <dt>Hosts</dt>
  <dd>{reach(preview.hosts)}</dd>
  <dt>Permissions</dt>
  <dd>
    {#if preview.permissions.length === 0}None{:else}
      <!-- Text: each `without` is a sentence the adapter's author wrote. -->
      <ul class="tf-ext-perms">
        {#each preview.permissions as permission (permission.id)}
          <li>{permissionLine(permission)}</li>
        {/each}
      </ul>
      <p class="tf-ext-perm-note">{PERMISSIONS_NOTE}</p>
    {/if}
  </dd>
  <dt>Limits</dt>
  <dd>{limitsLine(preview.limits)}</dd>
</dl>
