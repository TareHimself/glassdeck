executable(
  'glassdeck-shaderc',
  'glassdeck_shaderc.c',
  include_directories : [inc_include, inc_src, inc_panfrost],
  dependencies : [idep_getopt, idep_vtn, idep_nir, idep_mesautil, libpanfrost_model_dep],
  link_with : libpanfrost_compiler,
  c_args : [no_override_init_args],
)
