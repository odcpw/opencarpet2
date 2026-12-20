// Start the original opening without waiting for the renderer and engine.
import { startOpening, staticCampaign } from './static-campaign';

if (staticCampaign && !new URLSearchParams(location.search).has('folder'))
  await startOpening().welcome;

void import('./original').catch(error => {
  console.error(error);
  const status = document.getElementById('boot-status')!;
  status.textContent = 'Could not load the player. Reload to try again.';
  document.getElementById('boot-overlay')!.hidden = false;
});
