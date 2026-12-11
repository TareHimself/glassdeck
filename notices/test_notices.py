import unittest

from notices import Native, Notice, Refused, Section, merged, native_notices, render, satisfied, vendored_notices

ACCEPTED = frozenset({"MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception"})


class Expressions(unittest.TestCase):
    def test_one_licence(self):
        self.assertTrue(satisfied("MIT", ACCEPTED))
        self.assertFalse(satisfied("GPL-3.0-only", ACCEPTED))

    def test_or_needs_one_and_needs_all(self):
        self.assertTrue(satisfied("(MPL-2.0 OR Apache-2.0)", ACCEPTED))
        self.assertFalse(satisfied("MIT AND GPL-3.0-only", ACCEPTED))
        self.assertTrue(satisfied("GPL-3.0-only OR MIT AND Apache-2.0", ACCEPTED))

    def test_with_is_one_licence(self):
        self.assertTrue(satisfied("Apache-2.0 WITH LLVM-exception", ACCEPTED))
        self.assertFalse(satisfied("GPL-2.0-only WITH Classpath-exception-2.0", ACCEPTED))

    def test_unreadable_expressions_are_refused(self):
        for expression in ("", "MIT OR", "(MIT", "SEE LICENSE IN LICENSE.txt"):
            with self.assertRaises(Refused, msg=expression):
                satisfied(expression, ACCEPTED)


class Notices(unittest.TestCase):
    def test_the_same_text_is_listed_once(self):
        notices = merged([Notice("MIT", "text\n", ("b 1.0",)), Notice("MIT", "text", ("a 2.0",)), Notice("ISC", "other", ("c 1.0",))])
        self.assertEqual(notices, (Notice("ISC", "other", ("c 1.0",)), Notice("MIT", "text", ("a 2.0", "b 1.0"))))

    def test_a_text_with_backticks_gets_a_longer_fence(self):
        page = render("Glassdeck", [Section("Rust crates", (Notice("MIT", "see ```this```", ("a 1.0",)),))])
        self.assertIn("````text\nsee ```this```\n````", page)

    def test_an_empty_section_is_left_out(self):
        self.assertNotIn("## JavaScript packages", render("Glassdeck", [Section("JavaScript packages", ())]))

    def test_an_unnamed_licence_file_is_refused(self):
        with self.assertRaises(Refused) as refusal:
            vendored_notices([("glassdeck-gpu", "crates/glassdeck-gpu/LICENSE.new", "text")])
        self.assertIn("crates/glassdeck-gpu/LICENSE.new", str(refusal.exception))


class Natives(unittest.TestCase):
    SLANG = (Native("Slang", "slang", ("slang*.dll",)),)
    LICENCES = {"slang": [("LICENSE", "text")]}

    def test_each_licence_names_the_files_it_covers(self):
        notices = native_notices(self.SLANG, ["slang.dll", "slang-rt.dll"], self.LICENCES)
        self.assertEqual(notices, [Notice("Slang: LICENSE", "text", ("slang.dll", "slang-rt.dll"))])

    def test_a_file_no_native_names_is_refused(self):
        with self.assertRaises(Refused):
            native_notices(self.SLANG, ["slang.dll", "ffmpeg.dll"], self.LICENCES)

    def test_a_native_without_licences_is_refused(self):
        with self.assertRaises(Refused):
            native_notices(self.SLANG, ["slang.dll"], {})


if __name__ == "__main__":
    unittest.main()
