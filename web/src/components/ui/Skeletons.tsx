import { Skeleton } from 'antd';
import styles from './ui.module.css';

export interface ListSkeletonProps {
  rows?: number;
}

export function ListSkeleton({ rows = 5 }: ListSkeletonProps) {
  return (
    <div className={styles.skeletonStack}>
      {Array.from({ length: rows }).map((_, idx) => (
        <div key={idx} className={styles.skeletonRow}>
          <Skeleton active title={{ width: '32%' }} paragraph={{ rows: 1, width: ['72%'] }} />
        </div>
      ))}
    </div>
  );
}

export interface DetailSkeletonProps {
  sections?: number;
}

export function DetailSkeleton({ sections = 3 }: DetailSkeletonProps) {
  return (
    <div className="mb-stack-24">
      {Array.from({ length: sections }).map((_, idx) => (
        <div key={idx} className={styles.skeletonRow}>
          <Skeleton active title={{ width: '28%' }} paragraph={{ rows: 3 }} />
        </div>
      ))}
    </div>
  );
}
