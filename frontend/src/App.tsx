import React, { Suspense, lazy } from 'react';
import { BrowserRouter, Navigate, Route, Routes } from 'react-router-dom';
import { AuthorShell } from '@/components/AuthorShell';
import { ConsoleShell } from '@/components/ConsoleShell';
import { AuthorBookshelfPage } from '@/pages/AuthorBookshelfPage';
import { AuthorWritePage } from '@/pages/AuthorWritePage';
import { AuthorNotesPage } from '@/pages/AuthorNotesPage';

// Lazy-load Surface 2 (Engine / Agent Console) so Author Mode stays ultra-lightweight
const BookshelfPage = lazy(() =>
  import('@/pages/BookshelfPage').then((m) => ({ default: m.BookshelfPage })),
);
const PlannerPage = lazy(() =>
  import('@/pages/PlannerPage').then((m) => ({ default: m.PlannerPage })),
);
const StudioWorkbenchPage = lazy(() =>
  import('@/pages/StudioWorkbenchPage').then((m) => ({ default: m.StudioWorkbenchPage })),
);
const WorldInspectorPage = lazy(() =>
  import('@/pages/WorldInspectorPage').then((m) => ({ default: m.WorldInspectorPage })),
);
const ShortStoryPage = lazy(() =>
  import('@/pages/ShortStoryPage').then((m) => ({ default: m.ShortStoryPage })),
);
const ReferencesPage = lazy(() =>
  import('@/pages/ReferencesPage').then((m) => ({ default: m.ReferencesPage })),
);
const SettingsPage = lazy(() =>
  import('@/pages/SettingsPage').then((m) => ({ default: m.SettingsPage })),
);

const ConsoleLoadingFallback: React.FC = () => (
  <div className="max-w-5xl mx-auto p-10 text-center text-sm text-[var(--nf-ink-muted)]">
    正在载入引擎控制台模块…
  </div>
);

const ConsoleRoute: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <ConsoleShell>
    <Suspense fallback={<ConsoleLoadingFallback />}>{children}</Suspense>
  </ConsoleShell>
);

export const App: React.FC = () => {
  return (
    <BrowserRouter>
      <Routes>
        {/* =============================================================== */}
        {/* Surface 1 — 『作家极简模式』(Default Human Editorial Surface)    */}
        {/* =============================================================== */}
        <Route
          path="/"
          element={
            <AuthorShell>
              <AuthorBookshelfPage />
            </AuthorShell>
          }
        />
        <Route
          path="/books/:id/write"
          element={
            <AuthorShell>
              <AuthorWritePage />
            </AuthorShell>
          }
        />
        <Route
          path="/books/:id/write/:n"
          element={
            <AuthorShell>
              <AuthorWritePage />
            </AuthorShell>
          }
        />
        <Route
          path="/books/:id/notes"
          element={
            <AuthorShell>
              <AuthorNotesPage />
            </AuthorShell>
          }
        />

        {/* =============================================================== */}
        {/* Surface 2 — 『引擎与 Agent 控制台』(`/console/*`)                */}
        {/* =============================================================== */}
        <Route
          path="/console"
          element={
            <ConsoleRoute>
              <BookshelfPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/console/books/:id/planner"
          element={
            <ConsoleRoute>
              <PlannerPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/console/books/:id/chapters/:n"
          element={
            <ConsoleRoute>
              <StudioWorkbenchPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/console/books/:id/world"
          element={
            <ConsoleRoute>
              <WorldInspectorPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/console/books/:id/short"
          element={
            <ConsoleRoute>
              <ShortStoryPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/console/references"
          element={
            <ConsoleRoute>
              <ReferencesPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/console/settings"
          element={
            <ConsoleRoute>
              <SettingsPage />
            </ConsoleRoute>
          }
        />

        {/* =============================================================== */}
        {/* Legacy Direct Agent URLs (100% Backwards-Compatible in Console) */}
        {/* =============================================================== */}
        <Route
          path="/books/:id/planner"
          element={
            <ConsoleRoute>
              <PlannerPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/books/:id/chapters/:n"
          element={
            <ConsoleRoute>
              <StudioWorkbenchPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/books/:id/world"
          element={
            <ConsoleRoute>
              <WorldInspectorPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/books/:id/short"
          element={
            <ConsoleRoute>
              <ShortStoryPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/references"
          element={
            <ConsoleRoute>
              <ReferencesPage />
            </ConsoleRoute>
          }
        />
        <Route
          path="/settings"
          element={
            <ConsoleRoute>
              <SettingsPage />
            </ConsoleRoute>
          }
        />

        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </BrowserRouter>
  );
};

export default App;
