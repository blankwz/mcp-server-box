import React from 'react';
import { Card, Skeleton } from 'antd';

export interface StatCardProps {
  label: string;
  value: React.ReactNode;
  icon?: React.ReactNode;
  trend?: React.ReactNode;
  loading?: boolean;
  onClick?: () => void;
}

export const StatCard: React.FC<StatCardProps> = ({
  label,
  value,
  icon,
  trend,
  loading = false,
  onClick,
}) => {
  return (
    <Card
      className={onClick ? 'clickable-card' : undefined}
      onClick={onClick}
      styles={{ body: { padding: 20 } }}
    >
      {loading ? (
        <Skeleton active paragraph={{ rows: 1 }} title={{ width: '50%' }} />
      ) : (
        <div className="stat-card-body">
          <div className="stat-card-top">
            <span className="stat-card-label">{label}</span>
            {icon && <span className="stat-card-icon">{icon}</span>}
          </div>
          <div className="stat-card-value">{value}</div>
          {trend && <div className="stat-card-trend">{trend}</div>}
        </div>
      )}
    </Card>
  );
};
