/**
 * Home Page - Landing page
 */
import React from 'react';
import { Text, makeStyles, shorthands, tokens } from '@fluentui/react-components';
import { useBrandText } from '@t3-react/shared/hooks/useBrandText';

const useStyles = makeStyles({
  container: {
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'center',
    justifyContent: 'center',
    height: '100%',
    ...shorthands.padding(tokens.spacingVerticalXXXL),
    ...shorthands.gap(tokens.spacingVerticalL),
  },
  title: {
    fontSize: tokens.fontSizeHero900,
    fontWeight: tokens.fontWeightSemibold,
  },
  subtitle: {
    fontSize: tokens.fontSizeBase500,
    color: tokens.colorNeutralForeground3,
  },
});

export const HomePage: React.FC = () => {
  const classes = useStyles();
  const brand = useBrandText();

  return (
    <div className={classes.container}>
      <Text className={classes.title}>{brand('Welcome to T3000')}</Text>
      <Text className={classes.subtitle}>Select a device from the tree to get started</Text>
    </div>
  );
};

export default HomePage;
