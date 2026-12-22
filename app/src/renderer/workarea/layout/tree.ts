// A layout is a tree: stacks of tabs, and splits that have two parts each. Its
// types are the engine's, in work_layout.ts of the protocol.
//
// Nothing here changes what it is given. What stays the same in a new layout is
// the same object, so whoever draws it can see what has changed.

import type {
  LayoutNode,
  LayoutSplit,
  LayoutStack,
  LayoutTab,
  SplitDirection,
} from "@goober/protocol";

/** From the left and from the top. */
export const stacksOf = (node: LayoutNode): LayoutStack[] =>
  "stack" in node
    ? [node.stack]
    : [...stacksOf(node.split.a), ...stacksOf(node.split.b)];

export const tabsOf = (node: LayoutNode): LayoutTab[] =>
  stacksOf(node).flatMap(({ tabs }) => tabs);

export const stackOf = (
  node: LayoutNode,
  id: string,
): LayoutStack | undefined => stacksOf(node).find((stack) => stack.id === id);

/** The tab on display in it. */
export const frontOf = (
  stack: LayoutStack | undefined,
): LayoutTab | undefined => stack?.tabs.find(({ id }) => id === stack.active);

export const stackWith = (
  node: LayoutNode,
  tab: string,
): LayoutStack | undefined =>
  stacksOf(node).find(({ tabs }) => tabs.some(({ id }) => id === tab));

export const splitOf = (
  node: LayoutNode,
  id: string,
): LayoutSplit | undefined => {
  if ("stack" in node) return undefined;
  const { split } = node;
  return split.id === id
    ? split
    : (splitOf(split.a, id) ?? splitOf(split.b, id));
};

/**
 * What a tab shows, as one name. It stays the same when the tab moves and when
 * it is closed and opened again.
 */
export const thingOf = ({
  kind,
  ref,
}: Pick<LayoutTab, "kind" | "ref">): string => `${kind}/${ref ?? ""}`;

/** The tab that shows this already, if there is one. */
export const tabFor = (
  node: LayoutNode,
  thing: Pick<LayoutTab, "kind" | "ref">,
): LayoutTab | undefined =>
  tabsOf(node).find((tab) => thingOf(tab) === thingOf(thing));

/** The same tree with other stacks. */
export function changeStacks(
  node: LayoutNode,
  change: (stack: LayoutStack) => LayoutStack,
): LayoutNode {
  if ("stack" in node) {
    const stack = change(node.stack);
    return stack === node.stack ? node : { stack };
  }
  const { split } = node;
  const a = changeStacks(split.a, change);
  const b = changeStacks(split.b, change);
  return a === split.a && b === split.b ? node : { split: { ...split, a, b } };
}

/** The same tree with one split changed. */
export function changeSplit(
  node: LayoutNode,
  id: string,
  change: (split: LayoutSplit) => LayoutSplit,
): LayoutNode {
  if ("stack" in node) return node;
  const { split } = node;
  if (split.id === id) {
    const now = change(split);
    return now === split ? node : { split: now };
  }
  const a = changeSplit(split.a, id, change);
  const b = changeSplit(split.b, id, change);
  return a === split.a && b === split.b ? node : { split: { ...split, a, b } };
}

/** Bring a tab to the front of its stack. */
export const showTab = (node: LayoutNode, tab: string): LayoutNode =>
  changeStacks(node, (stack) =>
    stack.active === tab || !stack.tabs.some(({ id }) => id === tab)
      ? stack
      : { ...stack, active: tab },
  );

/** Without this tab. When it was in front, the one after it is next. */
export function withoutTabIn(stack: LayoutStack, tab: string): LayoutStack {
  const at = stack.tabs.findIndex(({ id }) => id === tab);
  if (at < 0) return stack;
  const tabs = stack.tabs.toSpliced(at, 1);
  const next = tabs[Math.min(at, tabs.length - 1)];
  const active = stack.active === tab ? (next?.id ?? null) : stack.active;
  return { ...stack, tabs, active };
}

/** Undefined when nothing is left. A split with one part left is that part. */
export function withoutEmpty(node: LayoutNode): LayoutNode | undefined {
  if ("stack" in node) return node.stack.tabs.length > 0 ? node : undefined;
  const { split } = node;
  const a = withoutEmpty(split.a);
  const b = withoutEmpty(split.b);
  if (a === undefined || b === undefined) return a ?? b;
  return a === split.a && b === split.b ? node : { split: { ...split, a, b } };
}

/**
 * Without this tab, and without the pane that it leaves empty. The last pane
 * stays, with nothing in it.
 */
export function withoutTab(node: LayoutNode, tab: string): LayoutNode {
  const left = changeStacks(node, (stack) => withoutTabIn(stack, tab));
  return withoutEmpty(left) ?? { stack: { ...topStack(left), active: null } };
}

/** The one at the top left. */
export const topStack = (node: LayoutNode): LayoutStack =>
  "stack" in node ? node.stack : topStack(node.split.a);

/** How deep it goes. A single stack is one deep. */
export const depthOf = (node: LayoutNode): number =>
  "stack" in node
    ? 1
    : 1 + Math.max(depthOf(node.split.a), depthOf(node.split.b));

/**
 * What stands next to each other in this direction, however it was split to get
 * there.
 */
export const along = (
  node: LayoutNode,
  direction: SplitDirection,
): LayoutNode[] =>
  "split" in node && node.split.direction === direction
    ? [...along(node.split.a, direction), ...along(node.split.b, direction)]
    : [node];

/**
 * What a user can tell apart about an arrangement: which tabs are together, in
 * which order, and what is beside what. Not the sizes, and not which tab is in
 * front.
 */
export function shapeOf(node: LayoutNode): string {
  if ("stack" in node)
    return `(${node.stack.tabs.map(({ id }) => id).join(" ")})`;
  const { direction } = node.split;
  return `${direction}[${along(node, direction).map(shapeOf).join("")}]`;
}
