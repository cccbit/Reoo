export type DictionaryId = "en_US" | "en_GB" | "tech";

export interface SpellErrorSpan {
  startCol: number;
  endCol: number;
  suggestion: string;
}

const COMMON_TYPOS: Record<string, string> = {
  teh: "the",
  adn: "and",
  taht: "that",
  wiht: "with",
  waht: "what",
  wich: "which",
  recieve: "receive",
  seperate: "separate",
  occured: "occurred",
  definately: "definitely",
  untill: "until",
  funtion: "function",
  retunr: "return",
  lenght: "length",
  heigth: "height",
  widht: "width",
  calss: "class",
  improt: "import",
  exprot: "export",
  cosnt: "const",
  stirng: "string",
  numebr: "number",
  booean: "boolean",
  documnet: "document",
  widnow: "window",
  elment: "element",
  compoent: "component",
  conifg: "config",
  defualt: "default",
  erorr: "error",
  mesage: "message",
  resposne: "response",
  reqeust: "request",
  sucess: "success",
  falied: "failed",
  availabe: "available",
  enviroment: "environment",
  langauge: "language",
  paramter: "parameter",
  refrence: "reference",
  stucture: "structure",
};

// 美式 / 英式拼写差异对照
const UK_ONLY_WORDS: Record<string, string> = {
  colour: "color",
  colours: "colors",
  centre: "center",
  behaviour: "behavior",
  optimise: "optimize",
  analyse: "analyze",
  licence: "license",
  organise: "organize",
  initialise: "initialize",
  customise: "customize",
  grey: "gray",
};

const US_ONLY_WORDS: Record<string, string> = {
  color: "colour",
  colors: "colours",
  center: "centre",
  behavior: "behaviour",
  optimize: "optimise",
  analyze: "analyse",
  organize: "organise",
  initialize: "initialise",
  customize: "customise",
  gray: "grey",
};

const WORD_RE = /\b[a-zA-Z]{3,24}\b/g;

/**
 * 轻量零卡顿拼写检查器（支持 en_US / en_GB / 代码技术词典）
 */
export function findSpellErrors(lineText: string, dict: DictionaryId): SpellErrorSpan[] {
  if (!lineText || lineText.length > 1500) return [];

  const chars = Array.from(lineText);
  const utf16ToCharIdx = new Int32Array(lineText.length + 1);
  let u16 = 0;
  for (let c = 0; c < chars.length; c++) {
    const step = chars[c].length;
    for (let k = 0; k < step; k++) {
      utf16ToCharIdx[u16 + k] = c;
    }
    u16 += step;
  }
  utf16ToCharIdx[lineText.length] = chars.length;

  const errors: SpellErrorSpan[] = [];
  WORD_RE.lastIndex = 0;
  let m: RegExpExecArray | null;

  while ((m = WORD_RE.exec(lineText)) !== null) {
    const lower = m[0].toLowerCase();
    let suggestion = COMMON_TYPOS[lower];
    if (!suggestion && dict === "en_US") {
      suggestion = UK_ONLY_WORDS[lower];
    } else if (!suggestion && dict === "en_GB") {
      suggestion = US_ONLY_WORDS[lower];
    }
    if (suggestion) {
      errors.push({
        startCol: utf16ToCharIdx[m.index],
        endCol: utf16ToCharIdx[m.index + m[0].length],
        suggestion,
      });
    }
  }

  return errors;
}
