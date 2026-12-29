import { describe, expect, it } from 'vitest';
import {
  SETTING_CATEGORIES,
  SETTING_DEFINITIONS,
  exportSettingsJson,
  getDefaultSettings,
  importSettingsJson,
  searchSettings,
  validateSettingValue,
} from './settings';

describe('Project Renaissance settings architecture', () => {
  it('registers more than 100 distinct, unique settings across all 11 categories', () => {
    expect(SETTING_CATEGORIES.length).toBe(11);
    expect(SETTING_DEFINITIONS.length).toBeGreaterThanOrEqual(110);

    const ids = new Set(SETTING_DEFINITIONS.map((d) => d.id));
    expect(ids.size).toBe(SETTING_DEFINITIONS.length);

    for (const cat of SETTING_CATEGORIES) {
      const count = SETTING_DEFINITIONS.filter((d) => d.category === cat.id).length;
      expect(count).toBeGreaterThanOrEqual(10);
    }
  });

  it('validates defaults and clamps numeric settings safely', () => {
    const defaults = getDefaultSettings();
    for (const def of SETTING_DEFINITIONS) {
      expect(validateSettingValue(def, defaults[def.id])).toBe(defaults[def.id]);
    }

    const fontSize = SETTING_DEFINITIONS.find((d) => d.id === 'appearance.fontSize')!;
    expect(validateSettingValue(fontSize, 999)).toBe(fontSize.max);
    expect(validateSettingValue(fontSize, 1)).toBe(fontSize.min);
    expect(validateSettingValue(fontSize, 'invalid')).toBeNull();

    const theme = SETTING_DEFINITIONS.find((d) => d.id === 'appearance.theme')!;
    expect(validateSettingValue(theme, 'light')).toBe('light');
    expect(validateSettingValue(theme, 'neon-rainbow')).toBeNull();
  });

  it('searches settings by label, description, id, and category', () => {
    expect(searchSettings('sidebar').length).toBeGreaterThanOrEqual(2);
    expect(searchSettings('redaction', 'privacy').length).toBe(1);
    expect(searchSettings('', 'appearance').length).toBe(12);
    expect(searchSettings('xyznonexistent').length).toBe(0);
  });

  it('exports and imports settings JSON with validation and safe skipping', () => {
    const defaults = getDefaultSettings();
    const modified = {
      ...defaults,
      'appearance.theme': 'light',
      'appearance.cornerRadius': 10,
    };

    const json = exportSettingsJson(modified);
    const result = importSettingsJson(json, defaults);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.values['appearance.theme']).toBe('light');
      expect(result.values['appearance.cornerRadius']).toBe(10);
      expect(result.updatedCount).toBe(2);
      expect(result.skippedCount).toBe(0);
    }

    const partial = importSettingsJson(
      JSON.stringify({
        values: {
          'appearance.theme': 'invalid-theme',
          'unknown.setting': true,
          'voice.highContrast': true,
        },
      }),
      defaults
    );
    expect(partial.ok).toBe(true);
    if (partial.ok) {
      expect(partial.values['appearance.theme']).toBe('dark');
      expect(partial.values['voice.highContrast']).toBe(true);
      expect(partial.updatedCount).toBe(1);
      expect(partial.skippedCount).toBe(2);
    }

    const bad = importSettingsJson('{not json', defaults);
    expect(bad.ok).toBe(false);
  });
});
