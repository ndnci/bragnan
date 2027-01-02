"use client";

import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap, type Schemas } from "@bragnan/sdk";
import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { api } from "./api";
import { valueKeys } from "./values";

/** Tables people make, with the columns they choose (ADR-0182, `crates/tables`). */
export type DataTable = Schemas["DataTable"];
export type TableDetail = Schemas["DataTableDetail"];
export type Field = Schemas["TableField"];
export type FieldKind = Schemas["TableFieldKind"];
export type FieldOptions = Schemas["TableFieldOptions"];
export type FieldRequest = Schemas["TableFieldRequest"];
export type TableRequest = Schemas["DataTableRequest"];
export type Choice = Schemas["TableChoice"];
export type Condition = Schemas["TableCondition"];
export type Op = Schemas["TableConditionOp"];
export type Sort = Schemas["TableSort"];
export type View = Schemas["TableView"];
export type ViewConfig = Schemas["TableViewConfig"];
export type ViewRequest = Schemas["TableViewRequest"];
export type RowDetail = Schemas["TableRowDetail"];
export type RowEvent = Schemas["TableRowEvent"];
export type Pin = Schemas["TablePin"];
export type TableFile = Schemas["TableFile"];
export type FileSheet = Schemas["TableFileSheet"];
export type TableImport = Schemas["TableImport"];
export type Labels = Record<string, string>;
/** The cells by the key of their column: text, number, yes or no, or a list of ids. */
export type Cell = string | number | boolean | string[] | null | undefined;
export type Cells = Record<string, Cell>;
export type Row = Omit<Schemas["TableRow"], "cells"> & { cells: Cells };

/** Rows shown at once. */
export const PAGE = 100;
/** What the server gives at once at most (`MAX_PAGE`): cards and a month are not in pages. */
export const MOST_ROWS = 500;
/** Columns of a table at most (`MAX_FIELDS`). */
export const MOST_FIELDS = 60;
/** What a column of a file can become (`import::KINDS`): the others name something of Bragnan, or are computed. */
export const IMPORTED_KINDS: readonly FieldKind[] = [
  "text",
  "long_text",
  "number",
  "money",
  "checkbox",
  "date",
  "date_time",
  "choice",
  "tags",
  "url",
  "email",
  "phone",
];

export const EVERYTHING: ViewConfig = {
  filter: { conditions: [], any: false },
  sort: [],
  hidden: [],
  group_by: null,
  split_by: null,
  against: null,
  period: null,
  date: null,
  measure: null,
  chart: null,
  widths: {},
};

export const tableKeys = {
  all: ["tables"] as const,
  lists: ["tables", "list"] as const,
  /** All that is read of one table. */
  of: (id: string) => ["detail", "rows", "row", "summary"].map((what) => ["tables", what, id] as const),
  list: (archived: boolean) => ["tables", "list", archived] as const,
  detail: (id: string) => ["tables", "detail", id] as const,
  rows: (id: string, query: unknown) => ["tables", "rows", id, query] as const,
  row: (id: string, row: string) => ["tables", "row", id, row] as const,
  pins: ["tables", "pins"] as const,
  imports: ["tables", "imports"] as const,
  summary: (id: string, request: unknown) => ["tables", "summary", id, request] as const,
};

export const cellsOf = (row: Schemas["TableRow"]) => row as Row;

/** The column that names a row: its first text, as the server decides. */
export const titleField = (fields: readonly Field[]) =>
  fields.find((f) => f.kind === "text") ?? fields.find((f) => f.kind !== "formula");

export function useTables(archived = false) {
  return useQuery({
    queryKey: tableKeys.list(archived),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/tables", { params: { query: { archived } } })),
  });
}

export function useTable(id: string | null | undefined) {
  return useQuery({
    queryKey: tableKeys.detail(id ?? ""),
    enabled: !!id,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/tables/{id}", { params: { path: { id: id ?? "" } } })),
  });
}

export type RowsQuery = Pick<ViewConfig, "filter" | "sort"> & { limit: number; offset: number };

export function useRows(id: string, { filter, sort, limit, offset }: RowsQuery, enabled = true) {
  const body = { ...filter, sort, limit, offset };
  return useQuery({
    enabled,
    queryKey: tableKeys.rows(id, body),
    // What was there stays while the next page, or what a filter leaves, comes.
    placeholderData: keepPreviousData,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.POST("/api/v1/tables/{id}/rows/find", { params: { path: { id } }, body })),
  });
}

/** Rows of a table to choose from, by their words. */
export function useRowChoices(id: string | null | undefined, search: string) {
  const body = { conditions: [], search: search || null, sort: [], limit: 30, offset: 0 };
  return useQuery({
    queryKey: tableKeys.rows(id ?? "", body),
    enabled: !!id,
    placeholderData: keepPreviousData,
    queryFn: () =>
      unwrap(api.POST("/api/v1/tables/{id}/rows/find", { params: { path: { id: id ?? "" } }, body })),
  });
}

export function useRow(id: string, row: string | null | undefined) {
  return useQuery({
    queryKey: tableKeys.row(id, row ?? ""),
    enabled: !!row,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      unwrap(api.GET("/api/v1/tables/{id}/rows/{row_id}", { params: { path: { id, row_id: row ?? "" } } })),
  });
}

export function useSummary(id: string, request: Schemas["TableSummaryRequest"], enabled = true) {
  return useQuery({
    queryKey: tableKeys.summary(id, request),
    enabled,
    placeholderData: keepPreviousData,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      unwrap(api.POST("/api/v1/tables/{id}/summary", { params: { path: { id } }, body: request })),
  });
}

/** What is read again once a table changed: itself, and the data of the pages that is counted in it. */
const readAgain = (qc: QueryClient) =>
  Promise.all([tableKeys.all, valueKeys.all].map((queryKey) => qc.invalidateQueries({ queryKey })));

function useTableMutation<TVars, TOut>(fn: (v: TVars) => Promise<TOut>) {
  const qc = useQueryClient();
  return useMutation({ mutationFn: fn, onSettled: () => readAgain(qc) });
}

export const useCreateTable = () =>
  useTableMutation((body: TableRequest) => unwrap(api.POST("/api/v1/tables", { body })));

export const useUpdateTable = (id: string) =>
  useTableMutation((body: TableRequest) =>
    unwrap(api.PATCH("/api/v1/tables/{id}", { params: { path: { id } }, body })),
  );

export const useDeleteTable = () =>
  useTableMutation((id: string) => unwrap(api.DELETE("/api/v1/tables/{id}", { params: { path: { id } } })));

export const useAddField = (id: string) =>
  useTableMutation((body: FieldRequest) =>
    unwrap(api.POST("/api/v1/tables/{id}/fields", { params: { path: { id } }, body })),
  );

export const useUpdateField = (id: string) =>
  useTableMutation(({ field, ...body }: FieldRequest & { field: string }) =>
    unwrap(
      api.PATCH("/api/v1/tables/{id}/fields/{field_id}", { params: { path: { id, field_id: field } }, body }),
    ),
  );

export const useDeleteField = (id: string) =>
  useTableMutation((field: string) =>
    unwrap(
      api.DELETE("/api/v1/tables/{id}/fields/{field_id}", { params: { path: { id, field_id: field } } }),
    ),
  );

export type RowToSave = { id?: string; cells: Cells; position?: number };

/** Adds and changes rows. A cell that changed is on screen at once, before the server answers. */
export function useSaveRows(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (rows: RowToSave[]) =>
      unwrap(
        api.POST("/api/v1/tables/{id}/rows", {
          params: { path: { id } },
          body: { rows: rows as Schemas["TableRowRequest"][] },
        }),
      ),
    onMutate: (rows) => {
      const changed = new Map(rows.flatMap((r) => (r.id ? [[r.id, r.cells] as const] : [])));
      if (changed.size === 0) return;
      qc.setQueriesData<Schemas["TablePage"]>({ queryKey: ["tables", "rows", id] }, (page) =>
        page
          ? {
              ...page,
              rows: page.rows.map((r) => {
                const cells = changed.get(r.id);
                return cells ? { ...r, cells: { ...r.cells, ...cells } as typeof r.cells } : r;
              }),
            }
          : page,
      );
    },
    // What was refused goes back to what the server has.
    onSettled: () => readAgain(qc),
  });
}

export const useDeleteRows = (id: string) =>
  useTableMutation((rows: string[]) =>
    unwrap(api.POST("/api/v1/tables/{id}/rows/delete", { params: { path: { id } }, body: { rows } })),
  );

export const useCreateView = (id: string) =>
  useTableMutation((body: ViewRequest) =>
    unwrap(api.POST("/api/v1/tables/{id}/views", { params: { path: { id } }, body })),
  );

export const useUpdateView = (id: string) =>
  useTableMutation(({ view, ...body }: ViewRequest & { view: string }) =>
    unwrap(
      api.PATCH("/api/v1/tables/{id}/views/{view_id}", { params: { path: { id, view_id: view } }, body }),
    ),
  );

export const useDeleteView = (id: string) =>
  useTableMutation((view: string) =>
    unwrap(api.DELETE("/api/v1/tables/{id}/views/{view_id}", { params: { path: { id, view_id: view } } })),
  );

/** What the person keeps on their home screen. */
export function useTablePins(enabled = true) {
  return useQuery({
    queryKey: tableKeys.pins,
    enabled,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/tables/pins")),
  });
}

export const usePinTable = (id: string) =>
  useTableMutation((body: Schemas["TablePinRequest"]) =>
    unwrap(api.PUT("/api/v1/tables/{id}/pin", { params: { path: { id } }, body })),
  );

/** The rows of a view, as a CSV file. */
export function useExportTable(id: string) {
  return useMutation({
    mutationFn: ({ filter, sort }: Pick<ViewConfig, "filter" | "sort">) =>
      unwrap(
        api.POST("/api/v1/tables/{id}/export", {
          params: { path: { id } },
          body: { ...filter, sort },
          parseAs: "text",
        }),
      ),
  });
}

/** A column of a file, and what the person makes of it. */
export type Planned = {
  /** Its place in the file. */
  from: number;
  take: boolean;
  /** The key of the column of the table it goes in; empty when it is made. */
  into: string;
  name: string;
  kind: FieldKind;
  /** What the server read in its values: its options go with that kind only. */
  guessed: FieldKind;
  options: FieldOptions;
  dayOrder: Schemas["TableDayOrder"] | null;
};

const plain = (name: string) => name.trim().toLowerCase();

/** What is proposed: every column that holds something, in the column of the table that has its name. */
export function startingPlan(sheet: FileSheet, fields: readonly Field[] = []): Planned[] {
  const used = new Set<string>();
  let made = 0;
  return sheet.columns.map((c, from) => {
    const same = fields.find(
      (f) => plain(f.name) === plain(c.name) && IMPORTED_KINDS.includes(f.kind) && !used.has(f.key),
    );
    if (same) used.add(same.key);
    // More columns than a table holds: the first ones.
    const take = c.filled > 0 && (!!same || fields.length + made < MOST_FIELDS);
    if (take && !same) made += 1;
    return {
      from,
      take,
      into: same?.key ?? "",
      name: c.name,
      kind: c.kind,
      guessed: c.kind,
      options: c.options,
      dayOrder: c.day_order ?? null,
    };
  });
}

/** Reads a file and says what it holds; nothing is made of it yet. */
export const useReadTableFile = () =>
  useMutation({
    mutationFn: (file: File) =>
      unwrap(
        api.POST("/api/v1/tables/imports", {
          params: { query: { file_name: file.name } },
          // The raw file is the body.
          body: file as unknown as number[],
          bodySerializer: (b: unknown) => b as BodyInit,
          headers: { "content-type": "application/octet-stream" },
        }),
      ),
  });

export const useStartImport = () =>
  useTableMutation(({ id, plan }: { id: string; plan: Schemas["TableImportRequest"] }) =>
    unwrap(api.POST("/api/v1/tables/imports/{id}/start", { params: { path: { id } }, body: plan })),
  );

/** The person's imports of the last day: read again while one is under way. */
export const useTableImports = () =>
  useQuery({
    queryKey: tableKeys.imports,
    queryFn: () => unwrap(api.GET("/api/v1/tables/imports")),
    refetchInterval: (q) => (q.state.data?.some((x) => x.status === "running") ? 1500 : false),
  });

/** Stops an import that is under way, or forgets one that is over. */
export const useStopImport = () =>
  useTableMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/tables/imports/{id}", { params: { path: { id } } })),
  );

/** What each kind of column can be compared with, in the order it is offered. */
export function opsOf(kind: FieldKind): readonly Op[] {
  switch (kind) {
    case "text":
    case "long_text":
    case "url":
    case "email":
    case "phone":
      return ["contains", "does_not_contain", "is", "is_not", "empty", "not_empty"];
    case "number":
    case "money":
    case "formula":
      return ["is", "is_not", "less", "at_most", "more", "at_least", "empty", "not_empty"];
    case "date":
    case "date_time":
      return ["is", "less", "at_most", "more", "at_least", "empty", "not_empty"];
    case "checkbox":
      return ["is"];
    default:
      return ["is", "is_not", "empty", "not_empty"];
  }
}

export const needsValue = (op: Op) => op !== "empty" && op !== "not_empty";

/** The conditions that are complete: one being written does not empty the table. */
export const complete = (conditions: readonly Condition[]) =>
  conditions.filter((c) => !needsValue(c.op) || !([null, undefined, ""] as unknown[]).includes(c.value));

/** What a view asks of the server, without the columns that are gone since. */
export function askedBy(config: ViewConfig, fields: readonly Field[], search: string) {
  const there = new Set(fields.map((f) => f.key));
  return {
    filter: {
      ...config.filter,
      conditions: complete(config.filter.conditions ?? []).filter((c) => there.has(c.field)),
      search: search.trim() || null,
    },
    sort: config.sort.filter((s) => there.has(s.field)),
  };
}
