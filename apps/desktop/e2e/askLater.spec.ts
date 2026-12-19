import { expect, test } from "@playwright/test";
import { askLater } from "../src/askLater";

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

test("an answer asked for later is used, unless it was stopped before the call or before the answer", async () => {
  const used: string[] = [];
  const asked: string[] = [];
  const answers = new Map<string, (answer: string) => void>();
  const ask = (name: string) => () => {
    asked.push(name);
    return new Promise<string>((answer) => answers.set(name, answer));
  };
  const use = (answer: string) => void used.push(answer);

  const stopUnasked = askLater(20, ask("stopped before the call"), use);
  stopUnasked();
  const stopOlder = askLater(0, ask("older"), use);
  await wait(5);
  stopOlder();
  askLater(0, ask("newer"), use);
  await wait(30);
  expect(asked).toEqual(["older", "newer"]);

  answers.get("newer")?.("newer");
  answers.get("older")?.("older");
  await wait(0);
  expect(used).toEqual(["newer"]);
});
