SELECT blob3 AS version, COUNT(DISTINCT blob18) * AVG(double2) AS instalaciones, SUM(_sample_interval * double2) AS sesiones
FROM tlaku_usage
WHERE blob1 = 'session_start' AND timestamp > NOW() - INTERVAL '7' DAY
GROUP BY version
ORDER BY instalaciones DESC
