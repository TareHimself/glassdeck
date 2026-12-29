import { expect, test } from "@playwright/test";
import { keyLines } from "../src/keyLines";

const CONFIG = `option("accent", "Accent", field.color(color.hex("#6aa8ff")))

action("record", "Record", { prevents_default = true })

action("scene", "Scene", { prevents_default = true }, function()
    option("number", "Scene", field.number(1))
end)
`;

const SCRIPT = `local record_key = script.actions.record
local scene_key = script.actions.scene

record_key.on_pressed(function(key: Key)
    keyboard.send(keyboard.keys.F13)
end)

scene_key.on_draw(function(key: Key, ui: Ui)
    if key.down then
        script.redraw()
    end
end)

script.actions.record.on_released(function(key: Key)
end)
`;

test("a key's lines are its declaration with its options", () => {
  expect(keyLines(CONFIG, "record")).toEqual([{ from: 3, to: 3 }]);
  expect(keyLines(CONFIG, "scene")).toEqual([{ from: 5, to: 7 }]);
});

test("a key's lines are its name and its handlers, however it's named", () => {
  expect(keyLines(SCRIPT, "record")).toEqual([{ from: 1, to: 1 }, { from: 4, to: 6 }, { from: 14, to: 15 }]);
  expect(keyLines(SCRIPT, "scene")).toEqual([{ from: 2, to: 2 }, { from: 8, to: 12 }]);
});

test("a key the text doesn't mention has no lines", () => {
  expect(keyLines(SCRIPT, "mute")).toEqual([]);
});
