<!--
  What an external adapter's release is and may do (#2031), as the install
  and the update dialogs show it before the reader confirms: its version and
  release, where it came from, the roles it claims, the pages its custom
  roles add to the nav (#2725), every host it may reach,
  the limits it asks for, and beside them each permission it asks for (#2659,
  ADR-0065), the author's sentence quoted as theirs. The words are
  `adapter-preview.ts`'s.

  An optional permission the reader has not chosen about yet has a switch,
  on until switched off (#2660); `declined` holds the ids switched off, for
  the confirm to send. A required one is a statement with no switch: the way
  out is not installing. `kept` is what an installed adapter asks for and
  holds (an update's dialog): an optional permission in it keeps the
  reader's earlier choice and is said, not asked again.
-->
<script lang="ts">
  import type { AdapterPreview, HeldPermission } from "../../ipc/sources";
  import { limitsLine, pagesLine, PERMISSIONS_NOTE, permissionLine, permissionSwitchName, reach, rolesLine } from "./adapter-preview";

  let {
    preview,
    declined = $bindable([]),
    kept = null,
  }: { preview: AdapterPreview; declined?: string[]; kept?: HeldPermission[] | null } = $props();

  /** Whether `permission` is asked about here: optional, and not chosen about before. */
  function choosable(permission: AdapterPreview["permissions"][number]): boolean {
    return !permission.required && !kept?.some((held) => held.id === permission.id);
  }

  function flip(id: string) {
    declined = declined.includes(id) ? declined.filter((other) => other !== id) : [...declined, id];
  }
</script>

<dl class="tf-facts">
  <dt>Version</dt>
  <dd>{preview.adapter_version} · {preview.tag ?? "no release"}</dd>
  <dt>From</dt>
  <dd class="tf-ext-from">{preview.source_url}</dd>
  <dt>Roles</dt>
  <dd>{rolesLine(preview.roles)}</dd>
  <dt>Pages</dt>
  <!-- Text: a page's name is the adapter author's, quoted. -->
  <dd>{pagesLine(preview.roles)}</dd>
  <dt>Hosts</dt>
  <dd>{reach(preview.hosts)}</dd>
  <dt>Permissions</dt>
  <dd>
    {#if preview.permissions.length === 0}None{:else}
      <!-- Text: each `without` is a sentence the adapter's author wrote. -->
      <ul class="tf-ext-perms" class:tf-ext-sws={preview.permissions.some(choosable)}>
        {#each preview.permissions as permission (permission.id)}
          {@const was = kept?.find((held) => held.id === permission.id)}
          {#if choosable(permission)}
            <li class="tf-ext-perm-sw">
              <button
                class="tf-stg-sw"
                role="switch"
                aria-checked={!declined.includes(permission.id)}
                aria-label={permissionSwitchName(permission.id)}
                onclick={() => flip(permission.id)}><i></i></button
              ><span>{permissionLine(permission)}</span>
            </li>
          {:else}
            <li>{permissionLine(permission, was?.held)}</li>
          {/if}
        {/each}
      </ul>
      <p class="tf-ext-perm-note">{PERMISSIONS_NOTE}</p>
    {/if}
  </dd>
  <dt>Limits</dt>
  <dd>{limitsLine(preview.limits)}</dd>
</dl>
