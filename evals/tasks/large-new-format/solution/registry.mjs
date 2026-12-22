import * as upper_ from './formats/upper.mjs';
import * as lower_ from './formats/lower.mjs';
import * as title_ from './formats/title.mjs';
import * as trim_ from './formats/trim.mjs';
import * as reverse_ from './formats/reverse.mjs';
import * as repeat_ from './formats/repeat.mjs';
import * as count_ from './formats/count.mjs';
import * as first_ from './formats/first.mjs';
import * as last_ from './formats/last.mjs';
import * as quote_ from './formats/quote.mjs';
import * as braces_ from './formats/braces.mjs';
import * as brackets_ from './formats/brackets.mjs';
import * as angle_ from './formats/angle.mjs';
import * as stars_ from './formats/stars.mjs';
import * as dashes_ from './formats/dashes.mjs';
import * as dots_ from './formats/dots.mjs';
import * as slashes_ from './formats/slashes.mjs';
import * as pipes_ from './formats/pipes.mjs';
import * as hash_ from './formats/hash.mjs';
import * as plus_ from './formats/plus.mjs';
import * as tabs_ from './formats/tabs.mjs';
import * as caret_ from './formats/caret.mjs';
import * as tilde_ from './formats/tilde.mjs';
import * as colon_ from './formats/colon.mjs';
import * as semicolon_ from './formats/semicolon.mjs';
import * as slug_ from './formats/slug.mjs';

const all = [upper_, lower_, title_, trim_, reverse_, repeat_, count_, first_, last_, quote_, braces_, brackets_, angle_, stars_, dashes_, dots_, slashes_, pipes_, hash_, plus_, tabs_, caret_, tilde_, colon_, semicolon_, slug_];

export function format(name, text) {
  const found = all.find((f) => f.name === name);
  if (!found) throw new Error(`unknown format: ${name}`);
  return found.apply(text);
}
