import React from 'react';
import { BrowserRouter, Navigate, Route, Routes } from 'react-router-dom';
import { AppShell } from '@/components/AppShell';
import { BookshelfPage } from '@/pages/BookshelfPage';
import { PlannerPage } from '@/pages/PlannerPage';
import { StudioWorkbenchPage } from '@/pages/StudioWorkbenchPage';
import { WorldInspectorPage } from '@/pages/WorldInspectorPage';
import { ShortStoryPage } from '@/pages/ShortStoryPage';
import { ReferencesPage } from '@/pages/ReferencesPage';
import { SettingsPage } from '@/pages/SettingsPage';

export const App: React.FC = () => {
  return (
    <BrowserRouter>
      <Routes>
        <Route
          path="/"
          element={
            <AppShell>
              <BookshelfPage />
            </AppShell>
          }
        />
        <Route
          path="/books/:id/planner"
          element={
            <AppShell>
              <PlannerPage />
            </AppShell>
          }
        />
        <Route
          path="/books/:id/chapters/:n"
          element={
            <AppShell>
              <StudioWorkbenchPage />
            </AppShell>
          }
        />
        <Route
          path="/books/:id/world"
          element={
            <AppShell>
              <WorldInspectorPage />
            </AppShell>
          }
        />
        <Route
          path="/books/:id/short"
          element={
            <AppShell>
              <ShortStoryPage />
            </AppShell>
          }
        />
        <Route
          path="/references"
          element={
            <AppShell>
              <ReferencesPage />
            </AppShell>
          }
        />
        <Route
          path="/settings"
          element={
            <AppShell>
              <SettingsPage />
            </AppShell>
          }
        />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </BrowserRouter>
  );
};

export default App;
