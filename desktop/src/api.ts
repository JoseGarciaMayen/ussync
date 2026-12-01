import { invoke } from "@tauri-apps/api/core";

export type Source = "EV" | "SEVIUS";

export interface FolderLinkDto {
  from: string;
  to: string;
}

export interface LayoutDto {
  template: string;
  ignoreSegments: string[];
  maxDepth: number | null;
  flattenPrefixes: string[];
  folderLinks: FolderLinkDto[];
}

export interface AccountDto {
  id: string;
  displayName: string;
  source: string;
}

export interface StatusDto {
  account: AccountDto | null;
  deviceId: string;
  libraryRoot: string | null;
  layout: LayoutDto;
  documents: number;
  courses: number;
  downloaded: number;
  pending: number;
  sessionOk: boolean;
}

export interface CourseDto {
  id: string;
  name: string;
  folder: string | null;
  selected: boolean;
  academicStart: number | null;
  isCurrentAcademic: boolean;
}

export type PlanAction =
  | "NEW"
  | "UPDATE"
  | "PRESENT"
  | "UNAVAILABLE"
  | "MISSING"
  | "IGNORED";

export interface PlanItemDto {
  key: string;
  courseId: string;
  courseName: string;
  filename: string;
  relativePath: string;
  evPath: string;
  source: Source;
  revision: string | null;
  size: number | null;
  action: PlanAction;
  present: boolean;
  availableFrom: string | null;
}

export interface ReconcileSummaryDto {
  relinked: number;
  missing: number;
  cleared: number;
  present: number;
}

export interface ReorganizeEntryDto {
  key: string;
  from: string;
  to: string;
}

export interface ReorganizeSummaryDto {
  planned: number;
  moved: number;
  skipped: number;
  entries: ReorganizeEntryDto[];
}

export interface TreeFileDto {
  name: string;
  relativePath: string;
  size: number;
}

export interface TreeDirDto {
  name: string;
  path: string;
  directories: TreeDirDto[];
  files: number;
  fileItems: TreeFileDto[];
}

export interface ScanResultDto {
  documents: number;
  courses: number;
}

export const api = {
  status: () => invoke<StatusDto>("status"),
  login: () => invoke<StatusDto>("login"),
  logout: () => invoke<void>("logout"),
  verifySession: () => invoke<boolean>("verify_session"),
  refreshCourses: () => invoke<CourseDto[]>("refresh_courses"),
  listCourses: () => invoke<CourseDto[]>("list_courses"),
  setCourseFolder: (id: string, folder: string | null) =>
    invoke<void>("set_course_folder", { id, folder }),
  setCourseSelected: (id: string, selected: boolean) =>
    invoke<void>("set_course_selected", { id, selected }),
  scan: () => invoke<ScanResultDto>("scan"),
  plan: () => invoke<PlanItemDto[]>("plan"),
  reconcile: () => invoke<ReconcileSummaryDto>("reconcile"),
  downloadPending: () => invoke<number>("download_pending"),
  downloadOne: (key: string) => invoke<void>("download_one", { key }),
  getLayout: () => invoke<LayoutDto>("get_layout"),
  setLayout: (layout: LayoutDto) => invoke<void>("set_layout", { layout }),
  previewLayout: (
    template: string,
    ignoreSegments?: string[],
    maxDepth?: number | null,
  ) =>
    invoke<string[]>("preview_layout", {
      template,
      ignoreSegments: ignoreSegments ?? null,
      maxDepth: maxDepth ?? null,
    }),
  pickLibraryRoot: () => invoke<string | null>("pick_library_root"),
  setLibraryRoot: (path: string) => invoke<StatusDto>("set_library_root", { path }),
  reorganize: (apply: boolean) => invoke<ReorganizeSummaryDto>("reorganize", { apply }),
  tree: () => invoke<TreeDirDto | null>("tree"),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  moveLibraryEntry: (from: string, toDir: string) =>
    invoke<void>("move_library_entry", { from, toDir }),
  copyLibraryEntry: (from: string, toDir: string) =>
    invoke<void>("copy_library_entry", { from, toDir }),
  renameLibraryEntry: (path: string, newName: string) =>
    invoke<void>("rename_library_entry", { path, newName }),
  createLibraryDir: (parent: string, name: string) =>
    invoke<void>("create_library_dir", { parent, name }),
  deleteLibraryEntry: (path: string) => invoke<void>("delete_library_entry", { path }),
  flattenLibraryDir: (
    dir: string,
    subdirs: string[],
    removeEmpty: boolean,
    tagMode: "none" | "prefix" | "suffix" = "none",
  ) => invoke<number>("flatten_library_dir", { dir, subdirs, removeEmpty, tagMode }),
  linkLibraryDirs: (sources: string[], targetDir: string, removeEmpty: boolean) =>
    invoke<number>("link_library_dirs", { sources, targetDir, removeEmpty }),
  setEvIgnore: (
    courseId: string,
    pathPrefix: string | null,
    filename: string | null,
    ignored: boolean,
  ) => invoke<void>("set_ev_ignore", { courseId, pathPrefix, filename, ignored }),
};
