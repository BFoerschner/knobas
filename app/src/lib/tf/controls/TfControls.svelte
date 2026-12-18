<!--
  The controls specimen (#2280): one example of every control and arrangement
  the design system's Controls section names, drawn with the real stylesheet
  and no style of its own. Nothing here does anything: it is the picture a UI
  ticket is held to. A control added to the section is added here in the same
  PR (`TfControls.test.svelte.ts` reads the section's table).
-->
<script lang="ts">
  import TfKey from "../TfKey.svelte";
  import TfMenu from "../TfMenu.svelte";
  import TfStateChip from "../TfStateChip.svelte";
  import TfPath from "../TfPath.svelte";
  import TfProgress from "../TfProgress.svelte";
  import TfCloneSign from "../repo/TfCloneSign.svelte";
  import { createApps } from "../openin/apps.svelte";
  import { filterKeys } from "../filter-keys";
  import type { CheckoutView, ViewBlock } from "../../ipc/entity";
  import TfLive from "../adapter-page/TfLive.svelte";
  import { PageWatch } from "../adapter-page/watch.svelte";
  import TfForm from "../blocks/TfForm.svelte";
  import TfBlocks, { type BlockHost } from "../blocks/TfBlocks.svelte";
  import type { FormBlock } from "../blocks/form";

  let layout = $state<"board" | "list">("board");
  let mine = $state(true);
  let failing = $state(false);
  let switchOn = $state(true);
  let switchOff = $state(false);
  let ticked = $state(true);
  let menuOpen = $state(false);
  let menuFace = $state<HTMLButtonElement | null>(null);

  /** The clone's sign, on a clone at a long Windows path: no application, and nothing it presses goes anywhere. */
  const SPECIMEN_PATH = String.raw`C:\Users\someone\source\repos\very\deep\nested\folders with spaces\payout-service`;
  const specimenCheckout: CheckoutView = {
    repo_entity_id: "specimen:payout-service",
    repo_url: null,
    path: SPECIMEN_PATH,
    found_by: "scan",
    clones_root: null,
    clone_command: null,
    tree: { status: "read", branch: "main", head: null, upstream: null, ahead: 1, behind: 0, changed: 2, untracked: 0, conflicted: 0 },
  };
  /** An adapter page's watch that never reads: the *Live* control at its rest. */
  const specimenWatch = new PageWatch({ read: () => Promise.resolve("gone") });
  const specimenApps = createApps({
    checkoutSettings: () => Promise.reject(new Error("the specimen has no applications")),
    setCheckoutApplications: () => Promise.reject(new Error("the specimen saves nothing")),
    openCheckout: () => Promise.resolve([]),
  });
  /**
   * A form block (#2907) as an adapter's page draws one, nothing changed yet: its foot says why *Save* is off just left
   * of its buttons, a read-only field is a greyed box, and a number is short with its unit after it. It sends nothing.
   */
  const specimenForm: FormBlock = {
    type: "form",
    title: "A form block, in its panel",
    fields: [
      { id: "key", label: "Key", read_only: true, kind: { type: "text", value: "lane-reefer" } },
      { id: "name", label: "Name", kind: { type: "text", value: "Reefer lane" } },
      { id: "speed", label: "Speed limit", hint: "km/h", kind: { type: "number", value: "25" } },
    ],
    save: { id: "save_specimen" },
  };
  const specimenHost: BlockHost = { hrefOf: () => "#/controls", hrefOfPath: () => null, place: null, viewState: null, act: () => {}, openRow: null, leftRow: () => null };
  /** Whether the picker's pill in the panel is pressed: it answers, and filters nothing. */
  let sameOnly = $state(false);
  const panelHost: BlockHost = {
    ...specimenHost,
    hrefOfPath: () => "#/controls",
    viewState: { values: () => (sameOnly ? ["same"] : []), href: () => "#/controls", hrefAt: () => "#/controls", enter: () => {}, go: (_, values) => (sameOnly = values.length > 0) },
  };
  const specimenLanes: ViewBlock = {
    type: "table",
    columns: [
      { label: "Process", kind: "text", width: null },
      { label: "Took", kind: "length", width: { type: "pixels", px: 72 } },
    ],
    rows: [
      { key: "one", path: null, cells: [{ type: "text", text: "Create order" }, { type: "length", ms: 842 }] },
      { key: "two", path: null, cells: [{ type: "text", text: "Book the container" }, { type: "length", ms: 12_400 }] },
    ],
    empty: "None.",
    no_match: null,
  };
  /** An adapter page's panel around an item's ways in, with a quiet line, a link and a foot (#2972). */
  const specimenWays: ViewBlock = {
    type: "panel",
    heading: "An item's panel, its heading in its box",
    sub: "a quiet line beside it",
    link: { label: "its link", path: "" },
    foot: "A quiet foot on the header's tint.",
    block: {
      type: "links",
      links: [
        { label: "Step through it", path: "" },
        { label: "Where it ended", path: "" },
        { label: "What it changed", path: "" },
      ],
    },
  };
  /**
   * Two adapter page panels side by side (#3014), one 380 px wide: its quiet line is too long to stand beside the
   * heading and wraps under it, and its block is a stack, a picker over its table.
   */
  const specimenPanels: ViewBlock = {
    type: "columns",
    columns: [
      { width: { type: "fraction", fr: 1 }, block: { type: "panel", heading: "A panel on an adapter's page", sub: "a quiet line that fits beside it", link: { label: "its link", path: "" }, block: specimenLanes } },
      {
        width: { type: "pixels", px: 380 },
        block: {
          type: "panel",
          heading: "A panel that holds a stack",
          sub: "a quiet line too long to stand beside the heading goes under it",
          link: { label: "its link", path: "" },
          block: { type: "stack", blocks: [{ type: "filters", pills: [{ label: "This lane", key: "scope", value: "same", count: 2, tone: null }], search: null, range: null, note: null }, specimenLanes] },
        },
      },
    ],
  };
</script>

<div class="tf-full">
  <header class="tf-fhead">
    <div>
      <h1>Controls</h1>
      <div class="tf-sub">The canonical header: primary, the other actions, Open in, then Sync now last.</div>
    </div>
    <div class="tf-acts">
      <button type="button" class="tf-btn tf-primary">New pull request</button>
      <button type="button" class="tf-btn">Edit</button>
      <button type="button" class="tf-btn tf-danger">Delete</button>
      <button type="button" class="tf-btn tf-ghost">Open in Gitea</button>
      <button type="button" class="tf-btn">Sync now</button>
    </div>
  </header>

  <header class="tf-fhead">
    <div>
      <h2>An adapter page's head</h2>
      <div class="tf-sub">Its actions, then the Live control where Refresh stands.</div>
    </div>
    <div class="tf-acts">
      <button type="button" class="tf-btn">Book repair</button>
      <TfLive watch={specimenWatch} source="Harbour yard" sourceId="specimen" fallback="5s" choice={null} own={null} />
    </div>
  </header>

  <div class="tf-wtabs" role="tablist" aria-label="Tab strip">
    <a href="#/controls" role="tab" aria-selected="true">Overview</a>
    <a href="#/controls" role="tab" aria-selected="false">Code</a>
    <a href="#/controls" role="tab" aria-selected="false">Conversation</a>
    <div class="tf-trail">
      <button type="button" class="tf-btn tf-sm">Connections <kbd>L</kbd></button>
      <button type="button" class="tf-btn tf-sm">Refresh</button>
    </div>
  </div>

  <div class="tf-fbar">
    <label class="tf-fsearch">
      <input type="text" placeholder="Filter" aria-label="Filter" {@attach filterKeys()} />
    </label>
    <div class="tf-fsearch tf-fsearch-in">
      <select class="tf-ffield" aria-label="Search in">
        <option>Order number</option>
        <option>Customer</option>
      </select>
      <label class="tf-fsearch-q"><input type="text" placeholder="Find an order" aria-label="Find an order" {@attach filterKeys()} /></label>
    </div>
    <label class="tf-fsel">
      Branch
      <select aria-label="Branch">
        <option>main</option>
        <option>release/2.4</option>
      </select>
    </label>
    <div class="tf-seg" role="group" aria-label="Layout">
      <button type="button" aria-pressed={layout === "board"} onclick={() => (layout = "board")}>Board</button>
      <button type="button" aria-pressed={layout === "list"} onclick={() => (layout = "list")}>List</button>
    </div>
    <div class="tf-fchips" role="group" aria-label="Show only">
      <button type="button" aria-pressed={mine} onclick={() => (mine = !mine)}>Mine</button>
      <button type="button" aria-pressed={failing} onclick={() => (failing = !failing)}>Failing</button>
    </div>
    <div class="tf-trail">
      <button type="button" class="tf-btn tf-sm">Save view</button>
    </div>
  </div>

  <!-- A narrowed table's foot (#2974): what the words narrowed, then the older rows, the field the ask reads, and the ask. -->
  <div class="tf-older tf-vt-foot">
    <p>7 of the newest 50 match. The server holds about 3,000.</p>
    <button type="button" class="tf-btn tf-sm tf-ghost">Older transfers</button>
    <label class="tf-fsel">
      Search in
      <select aria-label="Search in (the foot)">
        <option>Order number</option>
        <option>Customer</option>
      </select>
    </label>
    <button type="button" class="tf-btn tf-sm">Ask the server for a business key</button>
  </div>

  <div class="tf-wbody">
    <section aria-labelledby="tf-ctl-section">
      <div class="tf-ext-h">
        <h2 id="tf-ctl-section">A section heading with a small action</h2>
        <button type="button" class="tf-btn tf-sm">Check for updates</button>
      </div>
      <div class="tf-ext-row">
        <span class="tf-stg-sn">
          <b>A row</b>
          <span class="tf-dim">Small actions and an icon-only button, square at the row's height.</span>
        </span>
        <div class="tf-trail">
          <button type="button" class="tf-btn tf-sm">Open</button>
          <button type="button" class="tf-btn tf-sm tf-danger">Delete</button>
          <button type="button" class="tf-iconbtn tf-sm" aria-label="Toggle colour theme">
            <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
              <path d="M8 1a7 7 0 1 0 0 14A7 7 0 0 0 8 1zm0 12.5v-11a5.5 5.5 0 0 1 0 11z" />
            </svg>
          </button>
        </div>
      </div>
      <div class="tf-ext-row">
        <span class="tf-stg-sn">
          <b>A chip with its own buttons</b>
          <span class="tf-dim">Drawn as the chip's text: the word, which moves it, and Reset.</span>
        </span>
        <span class="tf-chip tf-info"
          ><button type="button" class="tf-chipbtn">In Progress</button>yours<button type="button" class="tf-chipbtn">Reset</button></span
        >
      </div>
      <div class="tf-ext-row">
        <span class="tf-stg-sn">
          <b>The clone's sign</b>
          <span class="tf-dim">Where a repository is read from; its path in the bubble, on hover and on focus.</span>
        </span>
        <TfCloneSign entityId="specimen:payout-service" checkout={specimenCheckout} source="Gitea" apps={specimenApps} copy={() => Promise.resolve()} />
      </div>
      <div class="tf-ext-row">
        <span class="tf-stg-sn">
          <b>A path on one line</b>
          <span class="tf-dim">Its middle gives way, so the folder at its end stays; whole on hover.</span>
        </span>
        <TfPath path={SPECIMEN_PATH} />
      </div>
    </section>

    <section aria-labelledby="tf-ctl-switch">
      <h2 id="tf-ctl-switch" class="tf-pane-h">A settings row's on/off</h2>
      <div class="tf-stg-row">
        <div class="tf-stg-l">
          <label id="tf-ctl-sw-on-l" for="tf-ctl-sw-on">The settings switch, on</label>
          <small>At the start of the control column, its top on the label's first line, no word beside it.</small>
        </div>
        <div class="tf-stg-c">
          <button id="tf-ctl-sw-on" type="button" class="tf-stg-sw" role="switch" aria-checked={switchOn} aria-labelledby="tf-ctl-sw-on-l" onclick={() => (switchOn = !switchOn)}
            ><i></i></button
          >
        </div>
      </div>
      <div class="tf-stg-row">
        <div class="tf-stg-l"><label id="tf-ctl-sw-off-l" for="tf-ctl-sw-off">The settings switch, off</label></div>
        <div class="tf-stg-c">
          <button id="tf-ctl-sw-off" type="button" class="tf-stg-sw" role="switch" aria-checked={switchOff} aria-labelledby="tf-ctl-sw-off-l" onclick={() => (switchOff = !switchOff)}
            ><i></i></button
          >
        </div>
      </div>
    </section>

    <!-- An adapter page's panel block (#2972), the one panel whose heading stands in its box: around an item's ways in,
         then one whose quiet line fits and a narrow one with a long line around a stack (#3014). -->
    <TfBlocks blocks={[specimenWays, specimenPanels]} host={panelHost} />

    <!-- A timeline's bar (#2794): a press at the end of its quiet line, drawn as the links before it (#2903). -->
    <div class="tf-tl-bar">
      <div class="tf-seg" role="group" aria-label="Show">
        <button type="button" aria-pressed="true">Everything</button>
        <button type="button" aria-pressed="false">Problems</button>
      </div>
      <span class="tf-tl-count">Showing entries 27 to 526 of 527. <a href="#/controls">Read the 500 before</a> · <button type="button">Go to the last entry</button></span>
    </div>

    <section class="tf-panel tf-headed" aria-labelledby="tf-ctl-panel">
      <header><h3 id="tf-ctl-panel">A panel's heading, above its box</h3></header>
      <div class="tf-rows">
        <div class="tf-r">
          <TfKey value="PAY-231" lead />
          <span class="tf-t">A key that leads a row, then <TfKey value="OPS-77" /> in a sentence</span>
          <span class="tf-rend"><TfStateChip text="In Progress" tone="info" /><TfStateChip text="FAILURE" tone="err" /></span>
        </div>
        <div class="tf-r">
          <span class="tf-t">A row's repeated actions stand in place of its last value on hover; a state's action stays</span>
          <span class="tf-rend tf-rowend">
            <span class="tf-dim tf-rowval">2 h ago</span>
            <button type="button" class="tf-btn tf-sm">Ack</button>
            <span class="tf-rowacts">
              <button type="button" class="tf-btn tf-sm tf-ghost">Pause</button>
              <button type="button" class="tf-btn tf-sm tf-ghost">Hide</button>
            </span>
          </span>
        </div>
        <div class="tf-r">
          <span class="tf-t">A menu draws in the host at the shell's root, placed from its opener</span>
          <span class="tf-rend">
            <button type="button" class="tf-btn tf-sm" aria-haspopup="menu" aria-expanded={menuOpen} bind:this={menuFace} onclick={() => (menuOpen = !menuOpen)}>More</button>
            <TfMenu bind:open={menuOpen} opener={menuFace} label="More">
              <button type="button" role="menuitem" onclick={() => (menuOpen = false)}>An item</button>
              <button type="button" role="menuitem" onclick={() => (menuOpen = false)}>Another item</button>
            </TfMenu>
          </span>
        </div>
        <div class="tf-r">
          <span class="tf-t">A menu's filter: the first row of a submenu of more than eight rows, the small height</span>
          <span class="tf-rend"><span class="tf-ctx-filter"><input type="text" placeholder="Filter" aria-label="Filter open with" {@attach filterKeys({ aside: true })} /></span></span>
        </div>
      </div>
    </section>

    <section class="tf-dialog" aria-labelledby="tf-ctl-dialog">
      <header><h2 id="tf-ctl-dialog">A dialog footer</h2></header>
      <div class="tf-body"><p>The extra action on the far left, what the primary waits for, then a ghost Cancel, then the primary.</p></div>
      <footer>
        <button type="button" class="tf-btn tf-ghost tf-danger tf-first">Delete</button>
        <p class="tf-dwhy" role="status">Name it first.</p>
        <button type="button" class="tf-btn tf-ghost">Cancel</button>
        <button type="button" class="tf-btn tf-primary" disabled>Save</button>
      </footer>
    </section>

    <section class="tf-dialog" aria-labelledby="tf-ctl-viewer">
      <header class="tf-dhead">
        <div class="tf-dtitle"><h2 id="tf-ctl-viewer">A viewer's title line</h2><p class="tf-dsub">Its action, then the Close; no footer.</p></div>
        <div class="tf-dctl">
          <div class="tf-acts">
            <button type="button" class="tf-btn">
              <svg class="tf-vglyph" viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2.5v7.5M4.75 6.75 8 10l3.25-3.25M3 13.5h10" /></svg>
              Download
            </button>
          </div>
          <span class="tf-dsep" aria-hidden="true"></span>
          <button type="button" class="tf-iconbtn tf-dclose" aria-label="Close">
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" /></svg>
          </button>
        </div>
      </header>
      <div class="tf-body"><p>A dialog that shows a thing and decides nothing.</p></div>
    </section>

    <section class="tf-dialog" aria-labelledby="tf-ctl-way">
      <header class="tf-dhead">
        <div class="tf-dtitle">
          <h2 id="tf-ctl-way">details</h2>
          <div class="tf-dsub">
            <nav class="tf-dway" aria-label="The way down">
              <button type="button" class="tf-dway-part">value</button>
              <span class="tf-dway-sep" aria-hidden="true">›</span>
              <span class="tf-dway-step">Decode payload</span>
              <span class="tf-dway-sep" aria-hidden="true">›</span>
              <span class="tf-dway-here" aria-current="location">details</span>
            </nav>
          </div>
        </div>
        <button type="button" class="tf-iconbtn tf-dclose" aria-label="Close">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" /></svg>
        </button>
      </header>
      <div class="tf-body"><p>A viewer opened over another: its sub line is the way down, each level's part a way back to it.</p></div>
    </section>

    <section class="tf-dialog" aria-labelledby="tf-ctl-danger">
      <header><h2 id="tf-ctl-danger">The danger pair</h2></header>
      <div class="tf-body">
        <p>Red text starts a destructive action; filled red confirms it.</p>
        <div><button type="button" class="tf-btn tf-danger">Delete note</button></div>
      </div>
      <footer>
        <button type="button" class="tf-btn tf-ghost">Cancel</button>
        <button type="button" class="tf-btn tf-primary tf-danger">Delete</button>
      </footer>
    </section>

    <section aria-labelledby="tf-ctl-decide">
      <h2 id="tf-ctl-decide" class="tf-pane-h">The one decision a screen exists for</h2>
      <div class="tf-decide">
        <button type="button" class="tf-btn tf-lg tf-yes">Link them <kbd>Y</kbd></button>
        <button type="button" class="tf-btn tf-lg tf-no">Not related <kbd>N</kbd></button>
        <button type="button" class="tf-btn tf-lg tf-ghost">Decide later <kbd>S</kbd></button>
      </div>
    </section>

    <section aria-labelledby="tf-ctl-wait">
      <h2 id="tf-ctl-wait" class="tf-pane-h">A long wait's bar</h2>
      <TfProgress done={62_000} total={148_000} label="Reading the items again" long />
      <TfProgress label="Reading the files" reading="No total yet: the track walks" long />
      <TfProgress label="Waiting" reading="Drawn once its wait had run 400 ms, as any wait not known to be long" />
      <h2 class="tf-pane-h">In a row, the track alone</h2>
      <TfProgress done={120} total={300} label="Syncing a source" row long />
      <h2 class="tf-pane-h">With an arrowhead, somewhere to go</h2>
      <TfProgress done={41} total={89} label="Downloading an update" row arrow long />
    </section>

    <TfForm block={specimenForm} host={specimenHost} />

    <section class="tf-dialog" aria-labelledby="tf-ctl-form">
      <header><h2 id="tf-ctl-form">A form</h2></header>
      <div class="tf-body">
        <div class="tf-formgrid">
          <label for="tf-ctl-short">A short field</label>
          <input id="tf-ctl-short" type="text" />
          <label for="tf-ctl-pick">A select</label>
          <select id="tf-ctl-pick"><option>main</option></select>
          <label for="tf-ctl-wide">A wide field, its label above it</label>
          <textarea id="tf-ctl-wide" rows="2"></textarea>
          <label class="tf-ck"><input type="checkbox" bind:checked={ticked} /> A tick takes the whole row, its words beside it</label>
          <p class="tf-dlg-note">A sentence takes the whole row. A disabled primary says what is missing here, in words.</p>
        </div>
      </div>
      <footer>
        <button type="button" class="tf-btn tf-ghost">Cancel</button>
        <button type="button" class="tf-btn tf-primary" disabled title="Name it first">Save</button>
      </footer>
    </section>
  </div>
</div>
