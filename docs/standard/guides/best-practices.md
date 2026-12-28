# Best Practices

Recommended practices for optimal `<app>` system operation.

## System Design

### Network Architecture
- Use dedicated VLAN for BACnet devices
- Assign static IP addresses
- Document network topology
- Implement firewall rules

### Device Configuration
- Use consistent naming conventions
- Document all settings
- Export configurations regularly
- Maintain firmware versions

### Data Management
- Set appropriate polling rates
- Archive old trend data
- Monitor database size
- Regular backups

## Operations

### Daily Tasks
- Check alarm status
- Review active overrides
- Monitor system health
- Verify auto-refresh working

### Weekly Tasks
- Review trend data
- Check communication logs
- Update schedules as needed
- Test alarm notifications

### Monthly Tasks
- Export configuration backups
- Review and optimize settings
- Update documentation
- Check disk space

## Security

- Change default passwords
- Limit user access
- Use HTTPS in production
- Keep software updated
- Monitor access logs
