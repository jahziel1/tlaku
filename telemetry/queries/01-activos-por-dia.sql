SELECT toDate(timestamp) AS dia, COUNT(DISTINCT blob18) * AVG(double2) AS instalaciones_activas
FROM tlaku_usage
WHERE blob1 = 'session_start' AND timestamp > NOW() - INTERVAL '30' DAY
GROUP BY dia
ORDER BY dia
