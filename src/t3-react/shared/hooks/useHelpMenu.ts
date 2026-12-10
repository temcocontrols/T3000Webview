/**
 * Help Menu Hook
 * Provides handlers for Help menu actions
 */

import { useState } from 'react';
import { HelpMenuService } from '@t3-react/services/helpMenuService';
import LogUtil from '@hvac/Util/LogUtil';

export function useHelpMenu() {
  const [loading, setLoading] = useState(false);

  /**
   * Handle Help Contents action
   */
  const handleContents = async () => {
    try {
      setLoading(true);
      await HelpMenuService.showContents();
    } catch (error) {
      LogUtil.Error('Failed to open help contents:', error);
    } finally {
      setLoading(false);
    }
  };

  /**
   * Handle Version History action
   */
  const handleVersionHistory = async () => {
    try {
      setLoading(true);
      await HelpMenuService.showVersionHistory();
    } catch (error) {
      LogUtil.Error('Failed to open version history:', error);
    } finally {
      setLoading(false);
    }
  };

  /**
   * Handle About Software action
   */
  const handleAboutSoftware = async () => {
    try {
      setLoading(true);
      await HelpMenuService.showAboutSoftware();
    } catch (error) {
      LogUtil.Error('Failed to open about software:', error);
    } finally {
      setLoading(false);
    }
  };

  /**
   * Handle Check For Updates action
   */
  const handleCheckUpdates = async () => {
    try {
      setLoading(true);
      await HelpMenuService.checkForUpdates();
    } catch (error) {
      LogUtil.Error('Failed to check for updates:', error);
    } finally {
      setLoading(false);
    }
  };

  /**
   * Handle Report an Issue action
   */
  const handleReportIssue = async () => {
    try {
      setLoading(true);
      await HelpMenuService.showReportIssue();
    } catch (error) {
      LogUtil.Error('Failed to open the report page:', error);
    } finally {
      setLoading(false);
    }
  };

  return {
    loading,
    handlers: {
      handleContents,
      handleReportIssue,
      handleVersionHistory,
      handleAboutSoftware,
      handleCheckUpdates,
    },
  };
}