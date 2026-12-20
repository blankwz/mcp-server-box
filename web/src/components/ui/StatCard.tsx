import React from 'react';
import { MetricInline } from './MetricInline';

export interface StatCardProps {
  label: string;
  value: React.ReactNode;
  icon?: React.ReactNode;
  trend?: React.ReactNode;
  loading?: boolean;
  onClick?: () => void;
}

export function StatCard({
  label,
  value,
  icon,
  trend,
  loading = false,
  onClick,
}: StatCardProps) {
  return (
    <MetricInline
      label={label}
      value={value}
      icon={icon}
      hint={trend}
      loading={loading}
      onClick={onClick}
    />
  );
}
