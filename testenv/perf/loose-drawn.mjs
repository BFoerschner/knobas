/**
 * A loose file drawn in a file list's viewer on the page `shown` (#2853): what stands under its header once its bytes are
 * read and any chain has run, never the line that it is reading or running, or that its read was refused. A file too
 * large or gone, whose words stand there too, would count: no case opens one.
 */
export const looseDrawn = (shown) =>
  `${shown} .tf-loose:not([data-shows=reading]):not([data-shows=refused]):not(:has(> [role=status].tf-empty)) > :not(header)`;
