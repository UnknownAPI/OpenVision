import '@testing-library/jest-dom/vitest';
import { cleanup } from '@testing-library/svelte';
import { afterEach } from 'vitest';

// Unmount whatever a test rendered before the next one starts.
afterEach(cleanup);
