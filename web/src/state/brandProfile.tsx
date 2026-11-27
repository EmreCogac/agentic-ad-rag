import { createContext, useContext, useMemo, useState, type ReactNode } from 'react';
import type { BrandProfile } from '../api/client';

export interface BrandProfileResult {
  profile: BrandProfile;
  /** The focus text the profile was generated with. */
  focus: string;
}

interface BrandProfileStore {
  result: BrandProfileResult | null;
  setResult: (result: BrandProfileResult | null) => void;
}

const BrandProfileContext = createContext<BrandProfileStore | null>(null);

/**
 * Keeps the last generated profile while the user switches tabs, so a result
 * that cost a model call is not lost. It is mounted only while connected, so
 * disconnecting clears it.
 */
export function BrandProfileProvider({ children }: { children: ReactNode }) {
  const [result, setResult] = useState<BrandProfileResult | null>(null);
  const value = useMemo(() => ({ result, setResult }), [result]);
  return <BrandProfileContext.Provider value={value}>{children}</BrandProfileContext.Provider>;
}

export function useBrandProfileStore(): BrandProfileStore {
  const value = useContext(BrandProfileContext);
  if (value === null) throw new Error('useBrandProfileStore must be used inside BrandProfileProvider');
  return value;
}
