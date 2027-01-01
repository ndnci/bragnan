"use client";

import {
  CheckIcon,
  Combobox,
  type ComboboxProps,
  type ComboboxStore,
  InputBase,
  Loader,
  Pill,
  PillsInput,
  ScrollArea,
  type StyleProp,
  type MantineSize,
  Tooltip,
  UnstyledButton,
  useCombobox,
} from "@mantine/core";
import { IconSearch } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { type KeyboardEvent, type ReactNode, useEffect, useState } from "react";
import { filterOptions, hasSearch, type Option, type OptionData, optionsOf } from "@/lib/options";

/** `run` gets what was being searched: the name of what to make, most often. */
export type ListAction = {
  label: string;
  icon?: ReactNode;
  /** What it brings is in the list itself, which stays open. */
  stays?: boolean;
  run: (search: string) => void;
};

/** The value of the option an action is, which no real option has. */
const ACTION = "bragnan:action:";

/** What a list takes, single or multiple: the look and the field around it are Mantine's. */
type Common = {
  data: OptionData;
  label?: ReactNode;
  description?: ReactNode;
  /** Under the field, so that it stays in line with the one beside it. */
  inputWrapperOrder?: ("label" | "input" | "description" | "error")[];
  error?: ReactNode;
  placeholder?: string;
  "aria-label"?: string;
  "data-autofocus"?: boolean;
  "data-reason-shown"?: boolean;
  required?: boolean;
  disabled?: boolean;
  size?: MantineSize;
  className?: string;
  w?: StyleProp<number | string>;
  mb?: StyleProp<number | string>;
  /** Said when nothing matches, or when there is nothing to choose. */
  nothingFoundMessage?: ReactNode;
  /** Which options a search keeps; by default, those that have its words. */
  filter?: (option: Option, search: string) => boolean;
  /** What is searched can be taken as it is, when no option says it: a model nobody listed yet. */
  creatable?: boolean;
  /** What the list can do besides choosing, always at its end: make what is missing, manage the list. */
  actions?: ListAction[];
  comboboxProps?: ComboboxProps;
  /** Opens at once: the list was just asked for, by something typed or pressed elsewhere. */
  startOpen?: boolean;
  /** The list was closed, with or without a choice. */
  onClosed?: () => void;
  /** The search, for a list whose options come from the server as someone types. */
  searchValue?: string;
  onSearchChange?: (search: string) => void;
  /** The server has not answered the search yet: the list says that it is looking, never that nothing matches. */
  searching?: boolean;
};

export type SelectProps = Common & {
  value: string | null;
  onChange: (value: string | null) => void;
  /** Choosing the chosen option again clears the field. @default true */
  allowDeselect?: boolean;
  clearable?: boolean;
  /** Before the chosen option; its own icon by default. */
  leftSection?: ReactNode;
};

export type MultiSelectProps = Common & {
  value: string[];
  onChange: (value: string[]) => void;
  maxValues?: number;
};

/** A phone opens its keyboard over the list when its search takes the focus: there, a tap asks for it. */
const typesByTouch = () => window.matchMedia("(pointer: coarse)").matches;

/**
 * A list people pick from (AGENTS.md, "Lists"). It opens on a click or a key; a list long enough to
 * be searched has a search field at its top, so what is chosen never turns into something to type over.
 */
export function Select({
  data,
  value,
  onChange,
  allowDeselect = true,
  clearable,
  leftSection,
  placeholder,
  required,
  nothingFoundMessage,
  filter,
  creatable,
  actions,
  comboboxProps,
  searchValue,
  onSearchChange,
  searching,
  startOpen,
  onClosed,
  ...field
}: SelectProps) {
  const tf = useTranslations("errors.fields");
  const list = useList({
    data,
    filter,
    creatable,
    actions,
    searchValue,
    onSearchChange,
    startOpen,
    onClosed,
  });
  // The chosen option may leave the list, when the server answers another search.
  const [kept, setKept] = useState<Option | null>(null);
  const chosen =
    list.all.find((o) => o.value === value) ??
    (kept?.value === value ? kept : null) ??
    (creatable && value ? { value, label: value } : null);
  const icon = leftSection ?? chosen?.icon;
  const canClear = clearable && value !== null && !field.disabled;

  return (
    <Combobox
      store={list.store}
      size={field.size}
      onOptionSubmit={(v) => {
        if (list.act(v)) return;
        const next = allowDeselect && v === value ? null : v;
        setKept(list.all.find((o) => o.value === next) ?? null);
        if (next !== value) onChange(next);
        list.store.closeDropdown();
        list.store.focusTarget();
      }}
      {...comboboxProps}
    >
      <Combobox.Target targetType="button" withExpandedAttribute>
        <InputBase
          {...field}
          component="button"
          type="button"
          pointer
          withAsterisk={required}
          // A button has no `aria-required`: it is said in words.
          aria-description={required ? tf("required") : undefined}
          leftSection={icon}
          leftSectionPointerEvents="none"
          rightSection={
            canClear ? <Combobox.ClearButton onClear={() => onChange(null)} /> : <Combobox.Chevron />
          }
          rightSectionPointerEvents={canClear ? "all" : "none"}
          onClick={() => list.store.toggleDropdown()}
          onKeyDown={list.typeAhead}
        >
          <span className="block truncate">
            {chosen?.label ?? <span className="text-muted">{placeholder}</span>}
          </span>
        </InputBase>
      </Combobox.Target>
      <List
        list={list}
        chosen={value === null ? [] : [value]}
        nothing={nothingFoundMessage}
        searching={searching}
      />
    </Combobox>
  );
}

export type SelectIconProps = Pick<
  Common,
  | "data"
  | "actions"
  | "searchValue"
  | "onSearchChange"
  | "searching"
  | "nothingFoundMessage"
  | "comboboxProps"
> & {
  value: string | null;
  onChange: (value: string) => void;
  /** Its name, which its tooltip says too: what is chosen now, and what a press does. */
  label: string;
  /** Under the options: what the list does not show. */
  note?: ReactNode;
  /** In a menu, the button is one of its items. */
  role?: "menuitem";
  onOpened?: (open: boolean) => void;
  className?: string;
  /** Left alone by the screenshot tour, when choosing changes something. */
  "data-tour"?: "skip";
  children: ReactNode;
};

/** The same list behind an icon, where there is no room for a field: what is chosen is its icon. */
export function SelectIcon({
  data,
  value,
  onChange,
  actions,
  searchValue,
  onSearchChange,
  searching,
  nothingFoundMessage,
  comboboxProps,
  label,
  note,
  role,
  onOpened,
  className,
  children,
  ...button
}: SelectIconProps) {
  const list = useList({
    data,
    actions,
    searchValue,
    onSearchChange,
    onOpened: () => onOpened?.(true),
    onClosed: () => onOpened?.(false),
  });
  const open = list.store.dropdownOpened;
  return (
    <Combobox
      store={list.store}
      position="bottom-end"
      width={264}
      offset={12}
      radius="md"
      shadow="lg"
      onOptionSubmit={(v) => {
        if (list.act(v)) return;
        list.store.closeDropdown();
        list.store.focusTarget();
        onChange(v);
      }}
      {...comboboxProps}
    >
      <Tooltip label={label} disabled={open}>
        {/* Mantine makes it a combobox, which a menu may not hold; the keyboard is in the search, not on it. */}
        <Combobox.Target
          targetType="button"
          withExpandedAttribute
          {...(role ? { role, "aria-activedescendant": undefined } : {})}
        >
          <UnstyledButton
            {...button}
            aria-label={label}
            className={className}
            onClick={() => list.store.toggleDropdown()}
            onKeyDown={list.typeAhead}
          >
            {children}
          </UnstyledButton>
        </Combobox.Target>
      </Tooltip>
      <List
        list={list}
        chosen={value === null ? [] : [value]}
        nothing={nothingFoundMessage}
        searching={searching}
        note={note}
      />
    </Combobox>
  );
}

/** The same list, for several choices: it stays open, and each choice can be taken away. */
export function MultiSelect({
  data,
  value,
  onChange,
  maxValues,
  placeholder,
  required,
  nothingFoundMessage,
  filter,
  creatable,
  actions,
  comboboxProps,
  searchValue,
  onSearchChange,
  searching,
  startOpen,
  onClosed,
  "aria-label": ariaLabel,
  "data-autofocus": autofocus,
  ...field
}: MultiSelectProps) {
  const list = useList({
    data,
    filter,
    creatable,
    actions,
    searchValue,
    onSearchChange,
    startOpen,
    onClosed,
  });
  const without = (v: string) => onChange(value.filter((x) => x !== v));
  const full = maxValues !== undefined && value.length >= maxValues;

  return (
    <Combobox
      store={list.store}
      size={field.size}
      onOptionSubmit={(v) => {
        if (list.act(v)) return;
        if (value.includes(v)) without(v);
        else if (!full) onChange([...value, v]);
        if (list.search) list.setSearch("");
      }}
      {...comboboxProps}
    >
      <Combobox.DropdownTarget>
        <PillsInput
          {...field}
          pointer
          withAsterisk={required}
          rightSection={<Combobox.Chevron />}
          rightSectionPointerEvents="none"
          onClick={() => !field.disabled && list.store.toggleDropdown()}
        >
          <Pill.Group>
            {value.map((v) => (
              <Pill key={v} withRemoveButton={!field.disabled} onRemove={() => without(v)}>
                {list.all.find((o) => o.value === v)?.label ?? v}
              </Pill>
            ))}
            {value.length === 0 && placeholder && <span className="text-muted">{placeholder}</span>}
            <Combobox.EventsTarget targetType="button" withExpandedAttribute>
              <PillsInput.Field
                type="hidden"
                aria-label={ariaLabel}
                data-autofocus={autofocus}
                disabled={field.disabled}
                data-reason-shown
                onKeyDown={(e) => {
                  const last = value.at(-1);
                  if (e.key === "Backspace" && last !== undefined) {
                    e.preventDefault();
                    without(last);
                  } else list.typeAhead(e);
                }}
              />
            </Combobox.EventsTarget>
          </Pill.Group>
        </PillsInput>
      </Combobox.DropdownTarget>
      <List list={list} chosen={value} nothing={nothingFoundMessage} full={full} searching={searching} />
    </Combobox>
  );
}

type ListState = {
  store: ComboboxStore;
  all: Option[];
  shown: ReturnType<typeof filterOptions>;
  /** What is typed, when it can be taken as it is. */
  typed: string | null;
  searchable: boolean;
  search: string;
  setSearch: (search: string) => void;
  typeAhead: (e: KeyboardEvent) => void;
  actions: ListAction[];
  /** Does the action an option stands for; false when the option is a real one. */
  act: (value: string) => boolean;
};

function useList(
  props: Pick<
    Common,
    "data" | "filter" | "creatable" | "actions" | "searchValue" | "onSearchChange" | "startOpen" | "onClosed"
  > & { onOpened?: () => void },
): ListState {
  const { data, filter, creatable, actions = [], searchValue, onSearchChange, startOpen, onClosed } = props;
  const [own, setOwn] = useState("");
  const search = searchValue ?? own;
  const setSearch = (next: string) => {
    setOwn(next);
    onSearchChange?.(next);
  };
  const searchable = creatable || onSearchChange !== undefined || hasSearch(data);
  const store = useCombobox({
    onDropdownOpen: () => {
      props.onOpened?.();
      if (searchable && !typesByTouch()) store.focusSearchInput();
      store.updateSelectedOptionIndex("active", { scrollIntoView: true });
    },
    onDropdownClose: () => {
      store.resetSelectedOption();
      if (search) setSearch("");
      onClosed?.();
    },
  });
  useEffect(() => {
    if (startOpen) store.openDropdown("keyboard");
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, when it comes on screen
  }, []);
  const all = optionsOf(data);
  const typed = search.trim();

  // Enter takes the first match.
  const { selectFirstOption, resetSelectedOption } = store;
  useEffect(() => {
    if (search) selectFirstOption();
    else resetSelectedOption();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only what is typed moves the choice
  }, [search]);

  return {
    store,
    all,
    typed: creatable && typed && !all.some((o) => o.value === typed) ? typed : null,
    shown: onSearchChange ? filterOptions(data, "") : filterOptions(data, search, filter),
    searchable,
    search,
    setSearch,
    actions,
    act: (value) => {
      if (!value.startsWith(ACTION)) return false;
      const action = actions[Number(value.slice(ACTION.length))];
      if (!action?.stays) store.closeDropdown();
      action?.run(typed);
      return true;
    },
    // Typing on the closed field searches at once; a short list goes to the option it starts.
    typeAhead: (e) => {
      if (e.key.length !== 1 || e.key === " " || e.ctrlKey || e.metaKey || e.altKey) return;
      e.preventDefault();
      store.openDropdown("keyboard");
      if (searchable) {
        setSearch(search + e.key);
        store.focusSearchInput();
        return;
      }
      const at = all.findIndex((o) => !o.disabled && o.label.toLowerCase().startsWith(e.key.toLowerCase()));
      if (at >= 0) window.setTimeout(() => store.selectOption(at), 0);
    },
  };
}

function List(props: {
  list: ListState;
  chosen: string[];
  nothing?: ReactNode;
  full?: boolean;
  searching?: boolean;
  note?: ReactNode;
}) {
  const t = useTranslations("common");
  const { list, chosen } = props;
  const option = (o: Option) => {
    const on = chosen.includes(o.value);
    return (
      <Combobox.Option
        key={o.value}
        value={o.value}
        active={on}
        aria-selected={on}
        disabled={o.disabled || (props.full && !on)}
        data-reason-shown
        // An option that is off stays readable: its hint says why.
        className={o.hint ? "data-[combobox-disabled]:opacity-100" : undefined}
      >
        <span className={`flex min-w-0 gap-2 ${o.hint ? "items-start" : "items-center"}`}>
          {/* With a line under the name, the icon stays at the height of the name. */}
          {o.icon && <span className="inline-flex h-[1lh] shrink-0 items-center">{o.icon}</span>}
          <span className="min-w-0 flex-1">
            <span className={`block [overflow-wrap:anywhere] ${o.disabled ? "opacity-70" : ""}`}>
              {o.label}
            </span>
            {o.hint && <span className="block text-[11px] leading-4 opacity-70">{o.hint}</span>}
          </span>
          {o.badge && <span className="inline-flex h-[1lh] shrink-0 items-center">{o.badge}</span>}
          {on && <CheckIcon size={11} className="h-[1lh] shrink-0 opacity-60" />}
        </span>
      </Combobox.Option>
    );
  };
  // Hundreds of time zones, models or files: nothing is drawn before the list opens.
  if (!list.store.dropdownOpened) return <Combobox.Dropdown hidden />;
  return (
    <Combobox.Dropdown>
      {list.searchable && (
        <Combobox.Search
          value={list.search}
          onChange={(e) => list.setSearch(e.currentTarget.value)}
          placeholder={t("searchList")}
          aria-label={t("searchList")}
          leftSection={<IconSearch size={14} aria-hidden="true" />}
          rightSection={props.searching ? <Loader size={14} aria-hidden="true" /> : undefined}
          onKeyDown={(e) => {
            if (e.key === "Escape") list.store.focusTarget();
            // The list is drawn at the end of the page: Tab goes on from the field it belongs to.
            if (e.key === "Tab") {
              list.store.targetRef.current?.focus();
              list.store.closeDropdown("keyboard");
            }
          }}
        />
      )}
      <Combobox.Options>
        <ScrollArea.Autosize mah={280} type="scroll" scrollbarSize={6}>
          {list.shown.map((x) =>
            "group" in x ? (
              <Combobox.Group key={x.group} label={x.group}>
                {x.items.map(option)}
              </Combobox.Group>
            ) : (
              option(x)
            ),
          )}
          {list.typed && (
            <Combobox.Option value={list.typed}>
              <span className="[overflow-wrap:anywhere]">{t("useTyped", { text: list.typed })}</span>
            </Combobox.Option>
          )}
          {list.shown.length === 0 && !list.typed && (
            // While the server looks, nothing is said to be missing: it may be about to come.
            <Combobox.Empty role="status" data-searching={props.searching || undefined}>
              {props.searching ? t("searching") : (props.nothing ?? t("noMatch"))}
            </Combobox.Empty>
          )}
        </ScrollArea.Autosize>
        {props.note && !props.searching && (
          <div className="px-2.5 py-1.5 text-xs text-muted">{props.note}</div>
        )}
        {list.actions.length > 0 && (
          <div className="mt-1 border-t border-line pt-1">
            {list.actions.map((a, i) => (
              <Combobox.Option key={a.label} value={`${ACTION}${i}`} aria-selected={false}>
                <span className="flex items-center gap-2 text-accent">
                  {a.icon && <span className="inline-flex shrink-0">{a.icon}</span>}
                  {a.label}
                </span>
              </Combobox.Option>
            ))}
          </div>
        )}
      </Combobox.Options>
    </Combobox.Dropdown>
  );
}
