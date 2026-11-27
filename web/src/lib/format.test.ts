import { describe, expect, it } from 'vitest';
import { describeProviderId, formatBytes } from './format';

describe('formatBytes', () => {
  it('uses binary units', () => {
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(1024)).toBe('1 KiB');
    expect(formatBytes(1_048_576)).toBe('1 MiB');
    expect(formatBytes(1_572_864)).toBe('1.5 MiB');
  });

  it('handles nonsense input', () => {
    expect(formatBytes(-1)).toBe('-');
    expect(formatBytes(Number.NaN)).toBe('-');
  });
});

describe('describeProviderId', () => {
  it('splits type, provider and model', () => {
    expect(describeProviderId('api:openai-compatible:text-embedding-3-small')).toEqual({
      typeKey: 'settings.type.api',
      provider: 'openai-compatible',
      model: 'text-embedding-3-small',
    });
    expect(describeProviderId('local:ollama:llama3:8b')).toEqual({
      typeKey: 'settings.type.local',
      provider: 'ollama',
      model: 'llama3:8b',
    });
  });

  it('labels the fake providers and keeps unknown shapes visible', () => {
    expect(describeProviderId('fake:test').typeKey).toBe('settings.type.test');
    expect(describeProviderId('weird')).toEqual({ typeKey: 'settings.type.other', provider: '-', model: 'weird' });
  });
});
