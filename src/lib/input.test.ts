import { expect, test } from "vitest";
import { whatIs } from "./input";

test.each([
  ["", "nothing"],
  [" \n ", "nothing"],
  ["https://youtu.be/jNQXAC9IVRw", "link"],
  ["  vimeo.com/76979871 ", "link"],
  ["HTTPS://EXAMPLE.ORG", "link"],
  ["https://youtu.be/a\nhttps://youtu.be/b", "links"],
  ["Schau mal: https://youtu.be/a und x.com/b/status/1", "links"],
  ["katzen videos", "words"],
  ["was ist node.js", "words"],
  ["node.js", "words"],
  ["und/oder", "words"],
  ["das hier youtu.be/a", "words"],
])("%j is %s", (text, kind) => {
  expect(whatIs(text)).toBe(kind);
});
