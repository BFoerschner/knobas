/**
 * How knobas names a loop's pass (#2962), the same for a column of values by step and a tick of the steps bar. An
 * adapter may leave a pass unnamed and hand its own `number` in place of a `label`; knobas then says *pass 87* itself.
 * A step always has a label (battery clause 44), so a step's name is its label.
 */

/** What a pass, or a column, hands to be named by. */
export interface Named {
  label?: string;
  number?: string;
}

/** What follows the word *pass* where knobas says it: a named pass's label (*pass B03*), an unnamed one's number (*pass 87*). */
export const passId = ({ label, number }: Named): string => label ?? number ?? "";

/** What a column or a tick is called where its name stands alone: its label, or *pass 87* for a pass left unnamed. */
export const labelOrPass = (named: Named): string => named.label ?? `pass ${passId(named)}`;
