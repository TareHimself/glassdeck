const SHOWN_ATTRIBUTES = new Set(["alt", "aria-label", "aria-roledescription", "aria-valuetext", "label", "name", "placeholder", "title"]);
/** What a list of choices, rows or messages calls its texts */
const SHOWN_PROPERTIES = new Set(["detail", "done", "label", "line", "name", "running", "status", "text", "title"]);
const CAPITALIZED = /^\p{Lu}\p{Ll}/u;
const WORD = /\p{L}{2}/u;
/** Starts with a capital and goes on with more words, or trails off: nothing the code itself needs looks like that. */
const SENTENCE = /^\p{Lu}[\p{L}'’]*( .*\p{L}|…)/u;
const FOR_DEVELOPERS = /^(console|Error|TypeError)$/;

function textOf(node) {
  if (node.type === "Literal") return typeof node.value === "string" ? node.value : "";
  return node.quasis.map((part) => part.value.cooked).join("{}");
}

/** Whether `node` is an argument of `console.…` or of a thrown error, which no screen shows. */
function isForDevelopers(node) {
  const call = node.parent;
  if (call.type !== "CallExpression" && call.type !== "NewExpression") return false;
  const callee = call.callee.type === "MemberExpression" ? call.callee.object : call.callee;
  return callee.type === "Identifier" && FOR_DEVELOPERS.test(callee.name);
}

/** Operators and conditionals give one of their sides, so a text in them is shown where their result is. */
function shownPlace(node) {
  const { parent } = node;
  const passesOn = parent.type === "LogicalExpression" || (parent.type === "ConditionalExpression" && parent.test !== node) || (parent.type === "BinaryExpression" && parent.operator === "+");
  if (passesOn || parent.type === "TSAsExpression") return shownPlace(parent);
  return parent.type === "JSXExpressionContainer" ? parent.parent : parent;
}

/** Such as `assets/{}/{}`, which is the same in every language */
const PATH = /^[a-z]+(\/[\w.{}-]+)+$/;
const hasWord = (text) => WORD.test(text.replaceAll("{}", " ")) && !PATH.test(text);

/** Whether `node` is what a tag shows: a child, or an attribute that is read out or shown. */
function isShownInTag(node) {
  const place = shownPlace(node);
  if (place.type === "JSXAttribute") return SHOWN_ATTRIBUTES.has(place.name.name);
  return place.type === "JSXElement" || place.type === "JSXFragment";
}

const isShownProperty = (node) => {
  const place = shownPlace(node);
  return place.type === "Property" && SHOWN_PROPERTIES.has(place.key.name);
};

/** Refuses a text that a screen has for itself instead of in `src/texts/en.ts`. */
export const noOwnText = {
  meta: { type: "problem", schema: [], messages: { ownText: "Move the text \"{{text}}\" to src/texts/en.ts, and show it with t()." } },
  create(context) {
    const report = (node, text) => context.report({ node, messageId: "ownText", data: { text: text.trim() } });
    const check = (node) => {
      const text = textOf(node);
      if (isForDevelopers(node)) return;
      const isText = SENTENCE.test(text) || (isShownInTag(node) && hasWord(text)) || (isShownProperty(node) && CAPITALIZED.test(text));
      if (isText) report(node, text);
    };
    return {
      JSXText: (node) => WORD.test(node.value) && report(node, node.value),
      Literal: check,
      TemplateLiteral: check,
    };
  },
};
