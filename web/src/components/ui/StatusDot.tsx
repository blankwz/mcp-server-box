import React from 'react';

export type StatusDotVariant = 'ok' | 'warn' | 'error' | 'idle';

export interface StatusDotProps {
  status: StatusDotVariant;
  label?: React.ReactNode;
  muted?: boolean;
}

export const StatusDot: React.FC<StatusDotProps> = ({ status, label, muted = false }) => {
  return (
    <span className="status-dot-wrap">
      <span className={`status-dot status-dot-${status}`} />
      {label !== undefined && (
        <span className={muted ? 'text-12 text-secondary' : 'text-13 text-primary'}>
          {label}
        </span>
      )}
    </span>
  );
};
