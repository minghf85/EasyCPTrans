import { useMemo, useState } from "react";
import {
  Link2,
  Mail,
  MapPin,
  Palette,
  Pencil,
  Phone,
  Plus,
  Regex,
  Search,
  Star,
  Tag,
  Trash2,
  X,
} from "lucide-react";
import { tr, type I18nKey, type Locale } from "../lib/i18n";
import { getTagDisplayName } from "../lib/tagDisplay";
import type { ManagedTag } from "../types";
import { TagRuleDrawer } from "./TagRuleDrawer";
import { Switch } from "./Switch";
import {
  buttonPrimary,
  focusRing,
  input,
  surface,
  transition,
} from "./ui";

/**
 * Ready-to-use regex rules for common content types.
 *
 * Each preset defines a tag name (stored in English), a display name key (localized),
 * color, and pattern. When enabled, the tag is created (if needed) with the English
 * name but displayed using the localized string.
 */
interface QuickRulePreset {
  /** Display name key for localization */
  nameKey: I18nKey;
  descKey: I18nKey;
  /** English tag name for backend storage */
  tagName: string;
  color: string;
  pattern: string;
  ignoreCase: boolean;
  icon: typeof Link2;
}

const QUICK_RULE_PRESETS: QuickRulePreset[] = [
  {
    nameKey: "tagPresetLink",
    descKey: "tagPresetLink",
    tagName: "Link",
    color: "#2563eb",
    pattern: "https?://[^\\s<>\"')]+",
    ignoreCase: false,
    icon: Link2,
  },
  {
    nameKey: "tagPresetEmail",
    descKey: "tagPresetEmail",
    tagName: "Email",
    color: "#16a34a",
    pattern: "[\\w.+-]+@[\\w-]+\\.[\\w.-]+",
    ignoreCase: true,
    icon: Mail,
  },
  {
    nameKey: "tagPresetPhone",
    descKey: "tagPresetPhone",
    tagName: "Phone",
    color: "#ea580c",
    pattern: "\\b(?:\\+?\\d{1,3}[-.\\s]?)?\\(?\\d{2,4}\\)?[-.\\s]?\\d{3,4}[-.\\s]?\\d{3,4}\\b",
    ignoreCase: false,
    icon: Phone,
  },
  {
    nameKey: "tagPresetPath",
    descKey: "tagPresetPath",
    tagName: "Path",
    color: "#64748b",
    pattern: "[A-Za-z]:\\\\[^\\s\"<>|?*]+",
    ignoreCase: false,
    icon: MapPin,
  },
  {
    nameKey: "tagPresetIp",
    descKey: "tagPresetIp",
    tagName: "IP",
    color: "#7c3aed",
    pattern: "\\b(?:\\d{1,3}\\.){3}\\d{1,3}\\b",
    ignoreCase: false,
    icon: MapPin,
  },
  {
    nameKey: "tagPresetColor",
    descKey: "tagPresetColor",
    tagName: "Color",
    color: "#db2777",
    pattern: "#[0-9a-fA-F]{6}\\b",
    ignoreCase: false,
    icon: Palette,
  },
];

interface Props {
  tags: ManagedTag[];
  tagCounts: Map<string, number>;
  busy: boolean;
  onCreate: (tag: string) => Promise<void>;
  onRename: (from: string, to: string) => Promise<void>;
  onDelete: (tag: string) => Promise<void>;
  onToggleCommon: (tag: string) => Promise<void>;
  onSetColor: (tag: string, color: string) => Promise<void>;
  onSetPattern: (
    tag: string,
    pattern: string | null,
    ignoreCase: boolean,
    extract: boolean,
  ) => Promise<void>;
  /** Atomic create-or-update for quick rules: avoids race between onCreate and onSetPattern. */
  onEnableQuickRule: (
    tagName: string,
    color: string,
    pattern: string,
    ignoreCase: boolean,
  ) => Promise<void>;
  locale: Locale;
}

/** One compact action in a tag row. Icon-only, so the tooltip carries the label. */
function RowAction({
  icon: Icon,
  label,
  onClick,
  disabled,
  active,
  danger,
  filled,
}: {
  icon: typeof Link2;
  label: string;
  onClick: () => void;
  disabled?: boolean;
  active?: boolean;
  danger?: boolean;
  filled?: boolean;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-pressed={active}
      onClick={onClick}
      disabled={disabled}
      className={`inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg ${transition} ${focusRing} disabled:pointer-events-none disabled:opacity-40 ${
        active
          ? "bg-blue-50 text-blue-700 hover:bg-blue-100"
          : danger
            ? "text-gray-400 hover:bg-red-50 hover:text-red-600"
            : "text-gray-400 hover:bg-gray-100 hover:text-gray-700"
      }`}
    >
      <Icon className="h-4 w-4" fill={filled ? "currentColor" : "none"} aria-hidden />
    </button>
  );
}

export function TagManagementPage({
  tags,
  tagCounts,
  busy,
  onCreate,
  onRename,
  onDelete,
  onToggleCommon,
  onSetColor,
  onSetPattern,
  onEnableQuickRule,
  locale,
}: Props) {
  const [draft, setDraft] = useState("");
  const [filter, setFilter] = useState("");
  const [editingTag, setEditingTag] = useState<string | null>(null);
  const [editingValue, setEditingValue] = useState("");
  const [message, setMessage] = useState("");

  /** The tag whose rule drawer is open, if any. */
  const [ruleTag, setRuleTag] = useState<string | null>(null);
  const ruleTagData = useMemo(
    () => (ruleTag ? tags.find((entry) => entry.name === ruleTag) ?? null : null),
    [ruleTag, tags],
  );

  /** Find which preset tags already exist and have a pattern set. */
  const presetStatus = useMemo(() => {
    const map = new Map<string, { enabled: boolean; tag: ManagedTag | null }>();
    for (const preset of QUICK_RULE_PRESETS) {
      const existing = tags.find((t) => t.name.toLowerCase() === preset.tagName.toLowerCase());
      map.set(preset.tagName, {
        enabled: Boolean(existing?.pattern),
        tag: existing ?? null,
      });
    }
    return map;
  }, [tags]);

  const sortedTags = useMemo(
    () =>
      [...tags].sort(
        (a, b) =>
          Number(b.common) - Number(a.common) ||
          Number(Boolean(b.system)) - Number(Boolean(a.system)) ||
          (tagCounts.get(b.name) ?? 0) - (tagCounts.get(a.name) ?? 0) ||
          a.name.localeCompare(b.name),
      ),
    [tags, tagCounts],
  );

  const visibleTags = useMemo(() => {
    const query = filter.trim().toLowerCase();
    if (!query) return sortedTags;
    return sortedTags.filter((tag) => {
      const display = getTagDisplayName(tag.name, locale).toLowerCase();
      return tag.name.toLowerCase().includes(query) || display.includes(query);
    });
  }, [sortedTags, filter, locale]);

  const handleCreate = async () => {
    const value = draft.trim();
    if (!value) return;
    setMessage("");
    try {
      await onCreate(value);
      setDraft("");
      setMessage(tr(locale, "tagCreated"));
    } catch (err) {
      setMessage(String(err));
    }
  };

  const handleRename = async () => {
    if (!editingTag) return;
    const value = editingValue.trim();
    if (!value) return;
    setMessage("");
    try {
      await onRename(editingTag, value);
      setEditingTag(null);
      setEditingValue("");
      setMessage(tr(locale, "tagRenamed"));
    } catch (err) {
      setMessage(String(err));
    }
  };

  const cancelRename = () => {
    setEditingTag(null);
    setEditingValue("");
    setMessage("");
  };

  const isDeviceTag = (tag: ManagedTag) => tag.id?.startsWith("sys-device-") ?? false;

  return (
    <div className="eacp-animate-fade space-y-6">
      <section className={`${surface} p-5 sm:p-6`} data-tour="tag-manager-page">
        <header className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="flex items-center gap-2 text-base font-semibold tracking-tight text-gray-900">
              <Tag className="h-5 w-5 text-blue-600" aria-hidden />
              {tr(locale, "tagManagement")}
            </h2>
            <p className="mt-1 text-sm text-gray-500">{tr(locale, "tagIntro")}</p>
          </div>
        </header>

        <div className="mt-4 flex flex-wrap items-center gap-2">
          <input
            id="new-tag-input"
            value={draft}
            onChange={(event) => {
              setDraft(event.target.value);
              setMessage("");
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter") void handleCreate();
            }}
            placeholder={tr(locale, "enterTagName")}
            disabled={busy}
            aria-label={tr(locale, "newTag")}
            className={`max-w-sm flex-1 ${input}`}
          />
          <button
            type="button"
            className={buttonPrimary}
            onClick={() => void handleCreate()}
            disabled={busy || !draft.trim()}
          >
            <Plus className="h-4 w-4" aria-hidden />
            {tr(locale, "addTag")}
          </button>

          <div className="relative ml-auto w-full sm:w-56">
            <Search
              className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-gray-400"
              aria-hidden
            />
            <input
              value={filter}
              onChange={(event) => setFilter(event.target.value)}
              placeholder={tr(locale, "tagFilterPlaceholder")}
              aria-label={tr(locale, "tagFilterPlaceholder")}
              className={`${input} py-1.5 pl-8 ${filter ? "pr-8" : ""}`}
            />
            {filter && (
              <button
                type="button"
                title={tr(locale, "searchClear")}
                aria-label={tr(locale, "searchClear")}
                onClick={() => setFilter("")}
                className={`absolute right-1 top-1/2 inline-flex h-7 w-7 -translate-y-1/2 items-center justify-center rounded-md text-gray-400 hover:bg-gray-100 hover:text-gray-700 ${transition} ${focusRing}`}
              >
                <X className="h-3.5 w-3.5" aria-hidden />
              </button>
            )}
          </div>
        </div>

        {message && (
          <p role="status" className="mt-3 text-sm text-gray-600">
            {message}
          </p>
        )}

        <div className="mt-5 border-t border-gray-100 pt-4">
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <h3 className="text-sm font-semibold text-gray-900">
              {tr(locale, "existingTags")}
            </h3>
            <span className="text-xs text-gray-500">
              {visibleTags.length} / {tags.length}
            </span>
          </div>
          <p className="mt-0.5 text-xs text-gray-500">{tr(locale, "existingTagsDesc")}</p>

          {tags.length === 0 ? (
            <p className="py-8 text-center text-sm text-gray-500">{tr(locale, "noTags")}</p>
          ) : visibleTags.length === 0 ? (
            <p className="py-8 text-center text-sm text-gray-500">{tr(locale, "tagNoMatch")}</p>
          ) : (
            <ul className="divide-y divide-gray-100">
              {visibleTags.map((tag) => {
                const count = tagCounts.get(tag.name) ?? 0;
                const editing = editingTag === tag.name;
                const deviceTag = isDeviceTag(tag);
                const canRename = deviceTag || !tag.system;
                const ruleOpen = ruleTag === tag.name;
                // System tags are maintained by the app and device tags are derived
                // from history: a pattern on either would award itself to unrelated
                // content — an `Image` rule would tag every text item mentioning it.
                const canHaveRule = !tag.system && !deviceTag;

                return (
                  <li
                    key={tag.name}
                    className="flex flex-wrap items-center gap-x-3 gap-y-2 py-3"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span
                          className="inline-flex items-center rounded-md px-2 py-0.5 text-sm font-medium"
                          style={{ backgroundColor: `${tag.color}18`, color: tag.color }}
                        >
                          #{getTagDisplayName(tag.name, locale)}
                        </span>
                        <span className="text-[11px] font-medium uppercase tracking-wide text-gray-400">
                          {deviceTag
                            ? tr(locale, "deviceName")
                            : tag.system
                              ? tr(locale, "functional")
                              : tr(locale, "custom")}
                        </span>
                        {tag.pattern && (
                          <span
                            title={tag.pattern}
                            className="inline-flex items-center gap-1 rounded-md bg-blue-50 px-1.5 py-0.5 text-[11px] font-medium text-blue-700"
                          >
                            <Regex className="h-3 w-3" aria-hidden />
                            {tr(locale, "tagRule")}
                            {tag.extract ? ` · ${tr(locale, "tagExtract")}` : ""}
                          </span>
                        )}
                      </div>
                      <p className="mt-0.5 text-xs text-gray-500">
                        {count} {tr(locale, "itemCount")} ·{" "}
                        {tag.common ? tr(locale, "topBar") : tr(locale, "hidden")}
                      </p>
                    </div>

                    {editing ? (
                      <div className="flex items-center gap-2">
                        <input
                          autoFocus
                          value={editingValue}
                          onChange={(event) => {
                            setEditingValue(event.target.value);
                            setMessage("");
                          }}
                          onKeyDown={(event) => {
                            if (event.key === "Enter") void handleRename();
                            if (event.key === "Escape") cancelRename();
                          }}
                          disabled={busy}
                          aria-label={tr(locale, "rename")}
                          className={`w-44 py-1.5 ${input}`}
                        />
                        <button
                          type="button"
                          className={`${buttonPrimary} px-2.5 py-1.5 text-xs`}
                          onClick={() => void handleRename()}
                          disabled={busy || !editingValue.trim()}
                        >
                          {tr(locale, "save")}
                        </button>
                        <button
                          type="button"
                          className={`px-2.5 py-1.5 text-xs font-medium text-gray-500 hover:bg-gray-100 hover:text-gray-700 ${transition} ${focusRing} rounded-lg`}
                          onClick={cancelRename}
                          disabled={busy}
                        >
                          {tr(locale, "cancel")}
                        </button>
                      </div>
                    ) : (
                      <div className="flex items-center gap-1">
                        {canHaveRule && (
                          <RowAction
                            icon={Regex}
                            label={tr(locale, "tagPatternHint")}
                            active={ruleOpen}
                            onClick={() => setRuleTag(ruleOpen ? null : tag.name)}
                            disabled={busy}
                          />
                        )}
                        <RowAction
                          icon={Star}
                          label={tag.common ? tr(locale, "hideFromTopBar") : tr(locale, "showInTopBar")}
                          active={tag.common}
                          filled={tag.common}
                          onClick={() => void onToggleCommon(tag.name)}
                          disabled={busy}
                        />
                        <label
                          title={tr(locale, "color")}
                          className={`relative inline-flex h-8 w-8 shrink-0 cursor-pointer items-center justify-center rounded-lg hover:bg-gray-100 ${transition} focus-within:ring-2 focus-within:ring-blue-500`}
                        >
                          <span
                            aria-hidden
                            className="h-4 w-4 rounded-full border border-black/10"
                            style={{ backgroundColor: tag.color }}
                          />
                          <input
                            type="color"
                            value={tag.color}
                            onChange={(event) => void onSetColor(tag.name, event.target.value)}
                            disabled={busy}
                            aria-label={tr(locale, "color")}
                            className="absolute inset-0 h-full w-full cursor-pointer opacity-0"
                          />
                        </label>
                        <RowAction
                          icon={Pencil}
                          label={canRename ? tr(locale, "rename") : tr(locale, "protectedTag")}
                          disabled={busy || !canRename}
                          onClick={() => {
                            if (!canRename) return;
                            setEditingTag(tag.name);
                            setEditingValue(tag.name);
                            setMessage("");
                          }}
                        />
                        {!tag.system && (
                          <RowAction
                            icon={Trash2}
                            label={tr(locale, "delete")}
                            danger
                            disabled={busy}
                            onClick={() => void onDelete(tag.name)}
                          />
                        )}
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </section>

      {/* ── Quick Rules ── */}
      <section className={`${surface} p-5 sm:p-6`}>
        <header className="mb-4">
          <h2 className="flex items-center gap-2 text-base font-semibold tracking-tight text-gray-900">
            <Regex className="h-5 w-5 text-blue-600" aria-hidden />
            {tr(locale, "quickRules")}
          </h2>
          <p className="mt-1 text-sm text-gray-500">{tr(locale, "quickRulesDesc")}</p>
        </header>

        <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
          {QUICK_RULE_PRESETS.map((preset) => {
            const status = presetStatus.get(preset.tagName);
            const enabled = status?.enabled ?? false;
            const displayName = getTagDisplayName(preset.tagName, locale);
            const Icon = preset.icon;

            return (
              <div
                key={preset.tagName}
                className={`flex items-center gap-3 rounded-lg border p-3 ${transition} ${
                  enabled
                    ? "border-blue-200 bg-blue-50/60"
                    : "border-gray-200 bg-surface hover:border-gray-300"
                }`}
              >
                <span
                  className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-lg"
                  style={{ backgroundColor: `${preset.color}18`, color: preset.color }}
                  aria-hidden
                >
                  <Icon className="h-4 w-4" />
                </span>

                <div className="min-w-0 flex-1">
                  <h3 className="text-sm font-semibold text-gray-900">{displayName}</h3>
                  <p className="mt-0.5 truncate font-mono text-[11px] text-gray-500" title={preset.pattern}>
                    {preset.pattern}
                  </p>
                </div>

                {enabled && (
                  <RowAction
                    icon={Pencil}
                    label={tr(locale, "quickRuleCustomize")}
                    disabled={busy}
                    onClick={() => setRuleTag(preset.tagName)}
                  />
                )}
                <Switch
                  checked={enabled}
                  disabled={busy}
                  label={enabled ? tr(locale, "quickRuleEnabled") : tr(locale, "quickRuleEnable")}
                  onChange={(next) => {
                    if (next) {
                      void onEnableQuickRule(preset.tagName, preset.color, preset.pattern, preset.ignoreCase);
                    } else {
                      // Disable: remove the pattern but keep the tag
                      void onSetPattern(preset.tagName, null, false, false);
                    }
                  }}
                />
              </div>
            );
          })}
        </div>
      </section>
      {ruleTag && ruleTagData && (
        <TagRuleDrawer
          key={ruleTag}
          tag={ruleTagData}
          locale={locale}
          busy={busy}
          onSave={onSetPattern}
          onClose={() => setRuleTag(null)}
        />
      )}
    </div>
  );
}
