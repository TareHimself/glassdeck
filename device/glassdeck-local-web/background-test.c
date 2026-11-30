// Reads a background written by the Rust converter (glassdeck-package), so both sides agree on the format.
#include <gio/gio.h>
#include <glib/gstdio.h>
#include <string.h>

#include "background.h"

static const char* fixture;

static void reads_the_converters_web_background(void) {
  g_autoptr(GError) error = NULL;
  struct background* d = background_open(fixture, &error);
  g_assert_no_error(error);

  struct background_web web = {0};
  g_assert_true(background_web_content(d, &web, &error));
  g_assert_cmpstr(web.entry, ==, "web/index.html");
  g_assert_cmpstr(web.properties_json, ==, "{\"speed\":{\"type\":\"slider\",\"value\":7}}");

  struct background_entry script;
  g_assert_true(background_find(d, "web/js/app.js", &script));
  g_assert_cmpuint(script.offset % 4096, ==, 0);
  g_autoptr(GBytes) bytes = background_bytes(d, script, 0, script.len);
  g_assert_true(g_str_has_prefix(g_bytes_get_data(bytes, NULL), "export const answer = 42;"));
  g_autoptr(GBytes) tail = background_bytes(d, script, 7, 12);
  g_assert_cmpmem(g_bytes_get_data(tail, NULL), 5, "const", 5);

  struct background_entry missing;
  g_assert_false(background_find(d, "web/nope.js", &missing));
  background_web_clear(&web);
  background_free(d);
}

static void refuses_a_compressed_entry_by_name(void) {
  gsize len;
  g_autofree char* bytes = NULL;
  g_assert_true(g_file_get_contents(fixture, &bytes, &len, NULL));
  const uint8_t central[] = {0x50, 0x4b, 0x01, 0x02};
  char* last = NULL;
  for (char* p = bytes; (p = memmem(p, len - (gsize)(p - bytes), central, 4)); p++) last = p;
  g_assert_nonnull(last);
  last[10] = 8;
  g_autofree char* path = g_build_filename(g_get_tmp_dir(), "glassdeck-deflated.board", NULL);
  g_assert_true(g_file_set_contents(path, bytes, (gssize)len, NULL));

  g_autoptr(GError) error = NULL;
  g_assert_null(background_open(path, &error));
  g_assert_nonnull(strstr(error->message, "compressed"));
  g_assert_nonnull(strstr(error->message, "\""));
  g_unlink(path);
}

/* Opens the fixture with `from` changed to `to`, which must be as long, and returns why it's refused. */
static char* refused_with(const char* from, const char* to) {
  gsize len;
  g_autofree char* bytes = NULL;
  g_assert_true(g_file_get_contents(fixture, &bytes, &len, NULL));
  g_assert_cmpuint(strlen(from), ==, strlen(to));
  char* found = memmem(bytes, len, from, strlen(from));
  g_assert_nonnull(found);
  memcpy(found, to, strlen(to));
  g_autofree char* path = g_build_filename(g_get_tmp_dir(), "glassdeck-changed.board", NULL);
  g_assert_true(g_file_set_contents(path, bytes, (gssize)len, NULL));
  g_autoptr(GError) error = NULL;
  struct background* d = background_open(path, &error);
  g_assert_no_error(error);
  struct background_web web = {0};
  g_assert_false(background_web_content(d, &web, &error));
  background_free(d);
  g_unlink(path);
  return g_strdup(error->message);
}

static void refuses_decks_and_other_formats(void) {
  g_autofree char* deck = refused_with("\"deck\":", "\"none\":");
  g_assert_nonnull(strstr(deck, "isn't a .board"));
  g_autofree char* manifest = refused_with("{\n  \"format\": 1", "{\n  \"format\": 2");
  g_assert_nonnull(strstr(manifest, "the format isn't 1"));
  g_autofree char* text = refused_with("{\n  \"format\": 1,", "{\n  \"format\":\"\",");
  g_assert_nonnull(strstr(text, "the format isn't 1"));
  g_autofree char* details = refused_with("\n    \"format\": 1", "\n    \"format\": 2");
  g_assert_nonnull(strstr(details, "details aren't format 1"));
}

int main(int argc, char** argv) {
  g_test_init(&argc, &argv, NULL);
  fixture = g_test_build_filename(G_TEST_DIST, "tests", "web.board", NULL);
  g_test_add_func("/background/reads", reads_the_converters_web_background);
  g_test_add_func("/background/refuses-compressed", refuses_a_compressed_entry_by_name);
  g_test_add_func("/background/refuses-decks-and-other-formats", refuses_decks_and_other_formats);
  return g_test_run();
}
