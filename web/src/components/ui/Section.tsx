import React from 'react';
import styles from './ui.module.css';

export interface SectionProps {
  title?: React.ReactNode;
  description?: React.ReactNode;
  actions?: React.ReactNode;
  borderedHeader?: boolean;
  focusId?: string;
  children?: React.ReactNode;
}

export function Section({
  title,
  description,
  actions,
  borderedHeader = true,
  focusId,
  children,
}: SectionProps) {
  const hasHeader = title !== undefined || description !== undefined || actions !== undefined;

  return (
    <section className={styles.section} data-focus-id={focusId}>
      {hasHeader && (
        <div
          className={
            borderedHeader
              ? styles.sectionHead
              : `${styles.sectionHead} ${styles.sectionHeadNoBorder}`
          }
        >
          <div className={styles.sectionTitleGroup}>
            {title !== undefined && <h2 className={styles.sectionTitle}>{title}</h2>}
            {description !== undefined && <p className={styles.sectionDesc}>{description}</p>}
          </div>
          {actions !== undefined && <div className={styles.sectionExtra}>{actions}</div>}
        </div>
      )}
      {children}
    </section>
  );
}
