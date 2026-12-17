/** @vitest-environment jsdom */

import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import ViewToggleControl, { SPLIT_PRESETS } from './ViewToggleControl';

const modes = ['markup', 'split', 'preview'] as const;
const labels = { markup: 'Markup view', split: 'Split view', preview: 'Preview view' } as const;

function buttons() {
  return modes.map((mode) => screen.getByRole('button', { name: labels[mode] }));
}

afterEach(cleanup);

describe('ViewToggleControl semantic modes', () => {
  it.each(modes)('emits %s and presses only that mode', (mode) => {
    const onViewModeChange = vi.fn();
    render(<ViewToggleControl viewMode={mode} onViewModeChange={onViewModeChange} />);

    for (const candidate of modes) {
      const button = screen.getByRole('button', { name: labels[candidate] });
      expect(button).toHaveAttribute('aria-pressed', String(candidate === mode));
      expect(button.classList.contains('active')).toBe(candidate === mode);
    }

    fireEvent.click(screen.getByRole('button', { name: labels[mode] }));
    expect(onViewModeChange).toHaveBeenCalledExactlyOnceWith(mode);
  });

  it('keeps the selected mode pressed while every control is disabled', () => {
    render(<ViewToggleControl viewMode="preview" disabled />);

    for (const mode of modes) expect(screen.getByRole('button', { name: labels[mode] })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Preview view' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('gives semantic props precedence over legacy props', () => {
    const onViewModeChange = vi.fn();
    const onSelect = vi.fn();
    render(
      <ViewToggleControl
        viewMode="split"
        onViewModeChange={onViewModeChange}
        fraction={SPLIT_PRESETS.preview}
        onSelect={onSelect}
      />,
    );

    expect(screen.getByRole('button', { name: 'Split view' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: 'Preview view' })).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(screen.getByRole('button', { name: 'Markup view' }));
    expect(onViewModeChange).toHaveBeenCalledExactlyOnceWith('markup');
    expect(onSelect).not.toHaveBeenCalled();
  });
});

describe('ViewToggleControl legacy fractions', () => {
  it.each(modes)('keeps the %s preset callback and active tolerance', (mode) => {
    const onSelect = vi.fn();
    render(<ViewToggleControl fraction={SPLIT_PRESETS[mode] + 0.005} onSelect={onSelect} />);

    expect(screen.getByRole('button', { name: labels[mode] })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: labels[mode] }));
    expect(onSelect).toHaveBeenCalledExactlyOnceWith(SPLIT_PRESETS[mode]);
  });

  it('presses no button at a fraction between presets', () => {
    render(<ViewToggleControl fraction={0.3} />);

    for (const button of buttons()) expect(button).toHaveAttribute('aria-pressed', 'false');
  });
});
