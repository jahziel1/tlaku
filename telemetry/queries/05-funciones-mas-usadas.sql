SELECT blob2 AS funcion, SUM(_sample_interval * double1 * double2) AS usos
FROM tlaku_usage
WHERE blob1 = 'feature' AND timestamp > NOW() - INTERVAL '30' DAY
GROUP BY funcion
ORDER BY usos DESC
LIMIT 100
