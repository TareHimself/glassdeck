import type { BrokenSprite, CutError, Dims, GalleryProblem, IdError, ImageProblem, KeyProblem, LayerError, LibraryError, LibraryTask, PackageType, ResourceError, ResourceProblem, SecretProblem, SizeProblem, SpriteProblem, Unopenable, UnreadablePackage } from "./bindings";
import { t } from "./texts";

const describeId = ({ id }: IdError): string => t("errors.notAnId", { id });

function describeSize(problem: SizeProblem): string {
  const { w: width, h: height }: Dims = problem.size;
  switch (problem.type) {
    case "no_area":
      return t("errors.sizeWithoutArea");
    case "bigger_than_panel":
      return t("errors.biggerThanPanel", { width, height, panelWidth: problem.panel.w, panelHeight: problem.panel.h });
    case "outside_min_and_max":
      return t("errors.outsideMinAndMax", { width, height, minWidth: problem.min.w, minHeight: problem.min.h, maxWidth: problem.max.w, maxHeight: problem.max.h });
  }
}

const seconds = (value: number | null): string => (value === null ? "?" : value.toFixed(1));

function describeCut(problem: CutError): string {
  switch (problem.type) {
    case "crop":
      return t("errors.crop");
    case "empty_loop":
      return t("errors.emptyLoop");
    case "ends_after_the_video":
      return t("errors.loopTooLong", { end: seconds(problem.end), length: seconds(problem.length) });
  }
}

const IMAGE_PROBLEMS: Record<ImageProblem, (file: string) => string> = {
  cant_open: (file): string => t("errors.cantOpenFile", { file }),
  not_a_picture: (file): string => t("errors.notAPicture", { file }),
};

const TYPES: Record<PackageType, string> = {
  background: t("errors.aBackground"),
  widget: t("errors.aWidget"),
  effect: t("errors.anEffect"),
  key_set: t("errors.aKeySet"),
  controller: t("errors.aController"),
  layer: t("errors.aLayer"),
};

function describeSecret(problem: SecretProblem): string {
  switch (problem.type) {
    case "empty":
      return t("errors.emptySecret");
    case "too_long":
      return t("errors.secretTooLong", { longest: problem.longest });
    case "name":
      return t("errors.secretName", { option: problem.option });
    case "not_saved":
      return t("errors.secretNotSaved", { option: problem.option });
  }
}

/** `MAX_CELL_SIDE` in glassdeck-package's `sprite.rs` */
const LONGEST_FRAME_SIDE = 2046;

function describeSprite(problem: SpriteProblem): string {
  switch (problem.type) {
    case "no_parts":
      return t("resourceErrors.missing", { name: problem.first });
    case "part_missing":
      return t("resourceErrors.missing", { name: problem.missing });
    case "part_without_sheet":
      return t("resourceErrors.missing", { name: problem.sheet });
    case "part_is_no_png":
      return t("resourceErrors.notAPng", { file: problem.part });
    case "part_size":
      return t("spriteErrors.partSize", problem);
    case "too_few_cells":
      return t("spriteErrors.tooFewCells", problem);
    case "empty_part":
      return t("spriteErrors.emptyPart");
    case "too_many_frames":
      return t("spriteErrors.tooManyFrames");
    case "malformed":
      return t("spriteErrors.malformed");
    case "not_a_sheet":
      return t("spriteErrors.notASheet", problem);
    case "cell_size":
      return t("spriteErrors.frameSize", { ...problem, longest: LONGEST_FRAME_SIDE });
    case "no_cells":
      return t("spriteErrors.noFrames");
    case "has_slots":
    case "slot_too_small":
      return t("spriteErrors.hasSlots");
    case "no_delay":
      return problem.frame === null ? t("spriteErrors.noDelay") : t("spriteErrors.noDelayOfFrame", { frame: problem.frame });
    case "not_a_frame":
      return t("spriteErrors.notAFrame", problem);
    case "delay_past_the_end":
      return t("spriteErrors.delayPastTheEnd", problem);
  }
}

export function describeBrokenSprite(broken: BrokenSprite): string {
  return broken.why === "mistake" ? describeSprite(broken.problem) : t("resourceErrors.unreadable");
}

function describeResourceName(problem: ResourceProblem): string {
  switch (problem.type) {
    case "name":
      return t("resourceErrors.name", { name: problem.name });
    case "not_in_a_half":
      return t("resourceErrors.wrongFolder");
    case "same_key":
      return t("resourceErrors.sameKey", problem);
    case "missing":
      return t("resourceErrors.missing", { name: problem.name });
  }
}

/** What is wrong with a file that is in a package's resources already. */
export function describeGalleryProblem({ file, mistake }: GalleryProblem): string {
  switch (mistake.about) {
    case "name":
      return t("resourceErrors.inFile", { file, problem: describeResourceName(mistake.problem) });
    case "sprite":
      return t("resourceErrors.inFile", { file, problem: describeSprite(mistake.problem) });
    case "unreadable":
      return t("resourceErrors.filesUnreadable", { file });
  }
}

function describeResource(problem: ResourceError): string {
  switch (problem.type) {
    case "name":
    case "empty_name":
      return t("resourceErrors.name", { name: problem.name });
    case "too_big_to_show":
      return t("resourceErrors.tooBigToShow", problem);
    case "not_found":
      return t("resourceErrors.notFound", problem);
    case "not_a_file":
      return t("resourceErrors.notAFile", problem);
    case "already_exists":
      return t("resourceErrors.alreadyExists", problem);
    case "into_itself":
      return t("resourceErrors.intoItself", problem);
    case "sprite_ending":
      return t("resourceErrors.spriteEnding");
    case "nothing_to_restore":
      return t("resourceErrors.nothingToRestore");
    case "gif_too_big":
      return t("resourceErrors.gifTooBig", problem);
    case "gif_unreadable":
      return t("resourceErrors.gifUnreadable", problem);
    case "gif_without_frames":
      return t("resourceErrors.gifWithoutFrames", problem);
    case "frame_size":
      return t("resourceErrors.frameSize", problem);
    case "sprite":
      return t("resourceErrors.inFile", { file: problem.file, problem: describeSprite(problem.problem) });
    case "sprite_unreadable":
      return t("resourceErrors.filesUnreadable", problem);
    case "delay_count":
      return t("resourceErrors.changedMeanwhile", problem);
    case "no_delay":
      return t("resourceErrors.noDelay");
    case "part_of_a_sprite":
      return t("resourceErrors.partOfASprite", problem);
    case "not_a_png":
      return t("resourceErrors.notAPng", problem);
    case "uneven_split":
      return t("resourceErrors.unevenSplit", problem);
    case "frame_count":
      return t("resourceErrors.frameCount", problem);
  }
}

function describeKey(key: string, { instead, taken }: KeyProblem): string {
  if (taken) return taken.why === "only_sent" ? t("layerErrors.onlySent", { key: taken.key }) : t("layerErrors.switchesLayers", { key: taken.key });
  const [first, second] = instead;
  if (first === undefined) return t("layerErrors.notAKey", { key });
  return t("layerErrors.notAKeyInstead", { key, instead: second === undefined ? first : t("layerErrors.or", { first, second }) });
}

export function describeLayerError(error: LayerError): string {
  switch (error.type) {
    case "malformed":
      return t("layerErrors.manifestMistake");
    case "dynamic_with_slots":
      return t("layerErrors.dynamicWithSlots", { name: error.sub_layer });
    case "old_placed_key":
      return t("layerErrors.oldPlacedKey", { set: error.set });
    case "placed_key_without_id":
      return t("layerErrors.placedKeyWithoutId", { set: error.set });
    case "placed_key_without_type":
      return t("layerErrors.placedKeyWithoutType", { id: error.id });
    case "visual_with_options":
      return t("layerErrors.visualWithOptions", { id: error.id });
    case "no_sub_layers":
      return t("layerErrors.noSubLayers");
    case "sub_layer_name":
      return error.problem === "luau_word" ? t("layerErrors.subLayerReserved", { name: error.name }) : t("layerErrors.subLayerName");
    case "sub_layer_name_taken":
      return t("layerErrors.subLayerTaken", { name: error.name });
    case "not_a_key":
      return describeKey(error.key, error.problem);
    case "not_declared":
      return t("layerErrors.notInSet", { set: error.set, id: error.id });
    case "wrong_type":
      return t("layerErrors.wrongKeyType", { set: error.set, id: error.id });
    case "set_not_listed":
      return t("layerErrors.setNotListed", { set: error.set });
    case "set_not_installed":
      return t("layerErrors.setNotInstalled", { set: error.set });
    case "layer_not_sent":
      return t("library.layerMissing", { id: error.layer });
    case "on_key":
      return t("layerErrors.onKey", { key: error.key, subLayer: error.sub_layer, problem: describeLayerError(error.problem) });
  }
}

const UNOPENABLE: Record<Extract<Unopenable, string>, string> = {
  needs_newer_glassdeck: t("library.itNeedsANewerGlassdeck"),
  manifest_mistake: t("library.itsManifestJsonHasAMistake"),
  files_unreadable: t("library.itsFilesCantBeRead"),
};

export function describeUnreadable({ id, why }: UnreadablePackage): string {
  return t("library.cantBeOpened", { id, why: typeof why === "string" ? UNOPENABLE[why] : describeLayerError(why.layer_mistake.problem) });
}

function describeTask(task: LibraryTask): string {
  switch (task.type) {
    case "pack":
      return t("libraryTaskErrors.pack", task);
    case "build_packages":
      return t("libraryTaskErrors.buildPackages");
    case "draw_keys":
      return t("libraryTaskErrors.drawKeys", task);
    case "read_options":
      return t("errors.optionsUnreadable");
    case "pick_file":
      return t("libraryTaskErrors.pickFile");
    case "delete":
      return t("libraryTaskErrors.delete", task);
    case "delete_secrets":
      return t("libraryTaskErrors.deleteSecrets", task);
    case "show_in_explorer":
      return t("libraryTaskErrors.showInExplorer", task);
    case "save_picture":
      return t("libraryTaskErrors.savePicture");
    case "internal":
      return t("libraryTaskErrors.internal");
  }
}

/** What the app says about an error from its library. The error itself is in the app log. */
export function describeLibraryError(error: LibraryError): string {
  switch (error.kind) {
    case "missing_title":
      return t("errors.missingTitle");
    case "designed_key_untitled":
      return t("errors.keyWithoutTitle", { id: error.id });
    case "designed_key_id":
      return error.id === "" ? t("errors.keyWithoutId") : t("errors.keyIdTaken", { id: error.id });
    case "invalid_id":
      return describeId(error.problem);
    case "invalid_size":
      return describeSize(error.problem);
    case "invalid_version":
      return t("errors.notAVersion", { version: error.problem.version });
    case "invalid_linger":
      return t("errors.lingerRange", { longest: error.problem.longest ?? "?" });
    case "invalid_time":
      return t("errors.previewTime");
    case "invalid_resource":
      return describeResource(error.problem);
    case "invalid_layer":
      return describeLayerError(error.problem);
    case "invalid_secret":
      return describeSecret(error.problem);
    case "invalid_cut":
      return describeCut(error.problem);
    case "bad_image":
      return IMAGE_PROBLEMS[error.problem](error.file);
    case "not_built":
      return t("errors.notBuilt", { id: error.id });
    case "checker_unavailable":
      return t("library.checkerUnavailable");
    case "io":
      return t("common.fileFailed");
    case "failed":
      return describeTask(error.task);
    case "already_exists":
      return t("library.idTaken", { id: error.id });
    case "not_found":
      return t("library.notInLibrary", { id: error.id });
    case "layer_missing":
      return t("library.layerMissing", { id: error.id });
    case "bad_video":
      return t("library.thatVideoCantBeRead");
    case "still_converting":
      return t("library.stillConverting");
    case "not_a_package":
      return t("library.notAPackage");
    case "wrong_type":
      return t("errors.wrongType", { id: error.id, type: TYPES[error.wanted] });
    case "changed_on_disk":
      return t("common.changedOnDisk");
    case "deleted_on_disk":
      return t("common.deletedOnDisk");
    case "unreadable":
      return describeUnreadable(error);
  }
}
